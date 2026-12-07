//! The `redraw` event handler: folds Neovim's redraw stream into the shared
//! [`Snapshot`](crate::render::Snapshot).
//!
//! Implements [`nvim_rs::Handler`] over the child-process writer. Each `redraw`
//! notification is applied by a [`RedrawFold`] to a working copy that only it reads.
//! On `flush` the fold advances the sequence number and swaps the copy's redraw state
//! into the shared snapshot under one write lock, and the handler fires the front-end
//! wake callback only after that lock is dropped. The lock is never held across an
//! `.await`.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use nvim_rs::compat::tokio::Compat;
use nvim_rs::{Handler, Neovim};
use parking_lot::Mutex;
use rmpv::Value;
use tokio::process::ChildStdin;

use crate::command::Command;
use crate::highlight_cache::HighlightCache;
use crate::layout::{LayoutIntent, SplitOrientation};
use crate::open_channel::WaitRegistry;
use crate::recency::{RecencyWrite, RecencyWriter};
use crate::render::{
    Cell, Cmdline, CmdlineChunk, CursorShape, DefaultColors, HlAttr, MarkdownCursor, Message,
    ModeInfo, PendingConfirm, PreviewInfo, Pum, PumItem, Rgb, SharedSnapshot, Snapshot, TabFiles,
    ThemeColors, ThemeGroup, ToastChunk, Viewport, WinBuffer, WinInfo,
};
use crate::terminal::{TerminalId, TerminalRegistry};

/// A shared, drainable queue of [`LayoutIntent`]s.
///
/// Owned by [`crate::api::WolfCore`] (drained via `drain_intents`) and cloned
/// into the [`RedrawHandler`], which pushes onto it when a `wolf_layout`
/// notification arrives. It is a sibling of the render snapshot (NOT part of it):
/// intents are out-of-band events, not redraw frames, so pushing one does not
/// bump the snapshot `seq`.
pub type IntentQueue = Arc<Mutex<VecDeque<LayoutIntent>>>;

/// A shared, drainable queue of [`Command`]s.
///
/// Owned by [`crate::api::WolfCore`] (drained via `drain_commands`) and cloned
/// into the [`RedrawHandler`], which pushes onto it when a `wolf_command`
/// notification arrives. Like [`IntentQueue`] it is a sibling of the render
/// snapshot (NOT part of it): commands are out-of-band, user-triggered events, so
/// pushing one does not bump the snapshot `seq`.
pub type CommandQueue = Arc<Mutex<VecDeque<Command>>>;

/// A shared cell holding the captive Neovim's current working directory.
///
/// Owned by [`crate::api::WolfCore`] and cloned into the [`RedrawHandler`], which
/// writes it on each `wolf_cwd` notification (the `WolfDir` `DirChanged` autocmd
/// in `runtime/nvim/init.lua`). It is a sibling of the render snapshot (NOT part
/// of it): nvim's cwd is not render state, so updating it does not bump the
/// snapshot `seq`. The input pump reads it synchronously to scope the global MRU
/// store by nvim's live cwd when recording opened files; `None` means "not yet
/// reported".
pub type TrackedCwd = Arc<parking_lot::RwLock<Option<PathBuf>>>;

/// A shared cell holding every pane's navigation history (back/forward).
///
/// Owned by [`crate::api::WolfCore`] (read and moved by its `history_*` methods)
/// and cloned into the [`RedrawHandler`], which FOLDS a derived per-window
/// [`NavTarget`](crate::nav_history::NavTarget) into it after every `wolf_buffers`
/// / `wolf_preview` emit and PRUNES a closed window's stack on `win_close`. Like
/// [`IntentQueue`] / [`TrackedCwd`] it is a sibling of the render snapshot (NOT
/// part of it): history is out-of-band app state, mutated from FFI accessors that
/// also do blocking RPC, so it must not ride on the `Clone`-per-frame
/// [`Snapshot`]. Updating it does not bump the snapshot `seq`.
///
/// LOCK ORDER: `fold_nav_targets` runs under the snapshot write lock and takes this mutex
/// second, with no `.await` or RPC between; the closed-window prune after a redraw batch and
/// the `WolfCore::history_*` side take this mutex ALONE (never while holding the snapshot
/// lock, never across a blocking query or its wait for a turn), so there is no lock-order
/// cycle.
///
/// A restart clones the SAME handler but empties this history first, because a
/// fresh nvim numbers its windows from 1000 again: a kept stack would become the
/// history of the fresh window that reuses its handle.
pub type NavHistoryCell = Arc<Mutex<crate::nav_history::NavHistory>>;

/// The front-end wake callback, invoked after each redraw `flush` and after each out-of-band
/// change a front-end reads, always with no lock held.
///
/// Runs on whichever thread made the change: a tokio worker, a terminal session's reader,
/// or the caller's own inside a `WolfCore` call. Hence `Send + Sync`, and the front-end
/// defers its pass onto its UI thread rather than running it inline.
pub type WakeFn = Arc<dyn Fn() + Send + Sync>;

/// Name of the out-of-band notification carrying the active buffer's absolute
/// path (`expand('%:p')`), emitted by the `WolfCurrentFile` autocmd in
/// `runtime/nvim/init.lua`. Routed separately from `redraw` in
/// [`RedrawHandler::handle_notify`].
const CURRENT_FILE_EVENT: &str = "wolf_current_file";

/// Name of the out-of-band notification carrying what every window is showing,
/// emitted by the `WolfBuffers` autocmds in `runtime/nvim/init.lua` (and once
/// immediately at setup). The payload is a single msgpack array of
/// `[win_id, buf_path, bufnr, is_drawer, terminal_id]` tuples for ALL windows of
/// EVERY tabpage (`nvim_list_wins()`; preview scratch panes are SKIPPED emit-side, which keeps this
/// map DISJOINT from [`Snapshot::previews`]); core WHOLESALE-REPLACES BOTH
/// [`Snapshot::buffers`] (named windows only, path-valued — unchanged) and the
/// parallel [`Snapshot::win_buffers`] (every window, [`WinBuffer`]-valued) with the
/// reported set. Routed separately from `redraw` in
/// [`RedrawHandler::handle_notify`]. `terminal_id` is the core terminal session a
/// placeholder buffer shows, `0` for any other buffer. A legacy 2-element tuple still
/// decodes, with `bufnr: 0`, `is_drawer` `false` and no session.
const BUFFERS_EVENT: &str = "wolf_buffers";

/// Name of the out-of-band notification carrying the per-window full-width flags,
/// emitted by the `WolfFullWidth` autocmds in `runtime/nvim/init.lua` (and once
/// immediately at setup). The payload is a single msgpack array of
/// `[win_id, full_width]` pairs for ALL windows in the current tabpage; core
/// WHOLESALE-REPLACES [`Snapshot::full_width`] with the reported set. Routed
/// separately from `redraw` in [`RedrawHandler::handle_notify`].
const FULL_WIDTH_EVENT: &str = "wolf_full_width";

/// Name of the out-of-band notification carrying the active window handle,
/// emitted by the `WolfLayout` `WinEnter` autocmd in `runtime/nvim/init.lua`.
/// Routed separately from `redraw` in [`RedrawHandler::handle_notify`].
const ACTIVE_WIN_EVENT: &str = "wolf_active_win";

/// Name of the out-of-band notification carrying the current TABPAGE handle,
/// emitted by the `wolf_setup_tabs` `TabEnter`/`TabNewEntered` autocmds in
/// `runtime/nvim/init.lua` (and once immediately at setup). Routed separately
/// from `redraw` in [`RedrawHandler::handle_notify`] into
/// [`Snapshot::current_tabpage`]. The front-end uses it as the cheap refocus
/// gate (mirrors [`ACTIVE_WIN_EVENT`]).
const TABPAGE_EVENT: &str = "wolf_tabpage";

/// Name of the out-of-band notification carrying a layout intent payload (a
/// split or a focus-direction move), emitted by the chord/Ex-command overrides
/// in `runtime/nvim/init.lua`. Routed separately from `redraw`.
const LAYOUT_EVENT: &str = "wolf_layout";

/// Name of the out-of-band notification carrying a command id (a user-triggered
/// `:Wolf<Pascal>` Ex-command or `require('wolf').<snake>()` Lua call), emitted by
/// the command registrations in `runtime/nvim/init.lua`. Routed separately from
/// `redraw`; folded into the sibling [`CommandQueue`].
const COMMAND_EVENT: &str = "wolf_command";

/// Name of the out-of-band notification carrying the captive Neovim's current
/// working directory (`getcwd()`), emitted by the `WolfDir` `DirChanged` autocmd
/// in `runtime/nvim/init.lua` (and once immediately at setup). Routed separately
/// from `redraw` in [`RedrawHandler::handle_notify`] into the [`TrackedCwd`] cell.
const CWD_EVENT: &str = "wolf_cwd";

/// Name of the out-of-band notification carrying the effective colors of the
/// optional `WolfCursor` / `WolfTitlebar` app-theme highlight groups, emitted by
/// the `WolfTheme` `ColorScheme` autocmd in `runtime/nvim/init.lua` (and once
/// immediately at setup). The payload is twenty flat integers
/// (`cursor_fg, cursor_bg, titlebar_fg, titlebar_bg`, then `g:terminal_color_0` to `_15`),
/// each a packed `0xRRGGBB` color or `-1` for an unset channel. Routed separately from
/// `redraw` in [`RedrawHandler::handle_notify`] into [`Snapshot::theme`]; the cursor
/// background and the sixteen terminal colours also go to the terminal sessions.
const THEME_EVENT: &str = "wolf_theme";

/// Name of the out-of-band notification carrying the set of preview windows and
/// their source Markdown buffers, emitted by the `WolfPreview` window-scan
/// autocmd in `runtime/nvim/init.lua` (and once immediately at setup). The payload
/// is a single msgpack array of
/// `[preview_win, source_bufnr, source_abs_path, source_full_width]` tuples; core
/// WHOLESALE-REPLACES [`Snapshot::previews`] with the reported set.
/// Routed separately from `redraw` in [`RedrawHandler::handle_notify`].
const PREVIEW_EVENT: &str = "wolf_preview";

/// Name of the out-of-band notification carrying a `[source_bufnr, changedtick]`
/// pair for a previewed Markdown source buffer, sent by the
/// `TextChanged`/`TextChangedI`/`BufWritePost` autocmds in `runtime/nvim/init.lua` when it
/// changes, by the preview window scan when a preview of it opens, and by the browser
/// preview's pin. Core UPSERTS the tick into [`Snapshot::markdown_ticks`]. Routed
/// separately from `redraw` in [`RedrawHandler::handle_notify`].
const MARKDOWN_DIRTY_EVENT: &str = "wolf_markdown_dirty";

/// Name of the out-of-band notification carrying a `[source_bufnr, line,
/// char_col]` triple for a previewed Markdown source buffer whose cursor moved OR which
/// was just entered, sent by the `CursorMoved`/`CursorMovedI`/`BufEnter`/
/// `BufWinEnter` autocmds in `runtime/nvim/init.lua`, and by the preview window scan when a
/// preview of it opens. `line` is 1-based (`line('.')`); `char_col` is a 0-based
/// CHARACTER column (`charcol('.') - 1`), NOT a byte column. Core UPSERTS the pair into
/// [`Snapshot::markdown_cursors`]. Routed separately from `redraw` in
/// [`RedrawHandler::handle_notify`].
///
/// The two BUFFER-ENTRY events are load-bearing for freshness: a switch to a previewed
/// buffer that keeps the window's cursor coordinates fires `BufEnter` and no `CursorMoved`.
/// They are exactly why the emitter also guards on `win_gettype() == ""`: a `bufload` of a
/// previewed, unloaded source fires both inside the autocmd window, where the buffer is
/// genuinely current but the cursor is a fabricated line 1 belonging to no user pane.
/// Without that guard a background-loaded source would report a bogus `(1, 0)` instead of
/// the `line == 0` "cursor unknown" sentinel the front-end relies on. See
/// [`crate::nvim::NvimProcess::setup_preview`] for the full guard list.
const MARKDOWN_CURSOR_EVENT: &str = "wolf_markdown_cursor";

/// Name of the out-of-band notification carrying every tabpage's tab-local
/// working directory, emitted by the `WolfTabs` autocmds in
/// `runtime/nvim/init.lua` (and once immediately at setup). The payload is a
/// single msgpack array of `[tabpage_handle, cwd]` pairs for ALL tabpages; core
/// WHOLESALE-REPLACES [`Snapshot::tab_cwds`] with the reported set. Routed
/// separately from `redraw` in [`RedrawHandler::handle_notify`].
const TAB_CWDS_EVENT: &str = "wolf_tab_cwds";

/// Name of the out-of-band notification carrying the Tier-1 open-file mirror,
/// emitted by the `WolfOpenFiles` autocmds in `runtime/nvim/init.lua` (and once
/// immediately at setup). The payload is a single msgpack array of
/// `[tabpage_handle, active_path, files[]]` triples for ALL tabpages; core
/// WHOLESALE-REPLACES [`Snapshot::open_files`] with the reported set. Routed
/// separately from `redraw` in [`RedrawHandler::handle_notify`].
const OPEN_FILES_EVENT: &str = "wolf_open_files";

/// Name of the out-of-band notification carrying one filesystem-changing buffer
/// event, emitted by the `WolfFsEvents` autocmds (`BufWritePost`/`BufFilePost`/
/// `BufDelete`, file buffers only) in `runtime/nvim/init.lua`. The same augroup
/// also emits the path-less refocus-edge force events (`ShellCmdPost`/
/// `FocusGained`), which arrive as `[event_name, ""]`. The payload
/// is `[event_name, abs_path]`. Routed separately from `redraw` in
/// [`RedrawHandler::handle_notify`] into the sibling
/// [`SearchRegistry`](crate::files::SearchRegistry), which debounces and
/// re-walks every live file-search session. It touches NO snapshot state: no
/// snapshot lock, no `seq` bump, and no handler-level wake (each session's own
/// wake fires when its rescan swaps).
const FS_CHANGED_EVENT: &str = "wolf_fs_changed";

/// Name of the out-of-band notification carrying the id of a terminal session whose
/// placeholder buffer Neovim wiped, emitted by the `WolfTerminals` `BufWipeout` autocmd in
/// `runtime/nvim/init.lua`. Routed into the terminal registry, which hangs the session up.
/// It touches no snapshot state (no snapshot lock, no `seq` bump), and it wakes the front-end
/// once the registry has dropped the session.
const TERMINAL_WIPED_EVENT: &str = "wolf_terminal_wiped";

/// Name of the out-of-band notification `_G.wolf_open_terminal` in `runtime/nvim/init.lua`
/// sends for a typed `:terminal` or any shorter form down to `:te`, carrying the current window.
/// Routed into the terminal registry, which starts a session in the window's tabpage cwd and
/// binds it there. It changes no snapshot state and fires no wake, because nothing a front-end
/// reads changes before the handler returns; the binding's own `wolf_buffers` emit wakes it.
/// Which notifications wake is the condition in specs/architecture.md#the-corefront-end-contract
const TERMINAL_OPEN_EVENT: &str = "wolf_terminal_open";

/// Name of the out-of-band notification `_G.wolf_split_pane` in `runtime/nvim/init.lua` sends
/// for a split command in a terminal pane, carrying the pane's session id and `"h"` or `"v"`.
/// Routed into the terminal registry, which splits as `<C-w>s` / `<C-w>v` do there and refuses
/// the drawer. It changes no snapshot state and fires no wake, for the reason
/// [`TERMINAL_OPEN_EVENT`]'s gives: the binding's own `wolf_buffers` emit wakes the front-end.
const TERMINAL_SPLIT_EVENT: &str = "wolf_terminal_split";

/// Name of the nvim→core barrier request, sent by `_G.wolf_sync_buffers` in
/// `runtime/nvim/init.lua` straight after a synchronous `wolf_buffers` emit. nvim-rs
/// applies notifications inline in its handler loop but spawns a request only after every
/// earlier notification is applied, so the answer tells Neovim that emit has landed in
/// the snapshot. [`RedrawHandler::handle_request`] answers it with `nil`.
const BARRIER_REQUEST: &str = "wolf_barrier";

/// Name of the out-of-band notification the `WolfWait` tracking in `runtime/nvim/init.lua` sends
/// when waited buffers close, carrying `[ids, status]`. Each id's wait ends with `status`. It
/// touches no snapshot state and fires no wake, because nothing a front-end reads changes; the
/// condition is in specs/architecture.md#the-corefront-end-contract
const WAIT_ENDED_EVENT: &str = "wolf_wait_ended";

/// Name of the nvim→core request the `WolfWait` tracking sends when a waited buffer is hidden,
/// carrying `[ids]`. [`RedrawHandler::handle_request`] answers with the ids whose command is
/// still connected, dropping the waits of the others.
const WAIT_LIVE_REQUEST: &str = "wolf_wait_live";

/// A notification `runtime/nvim/init.lua` sends core, decoded from its name by
/// [`LuaNotification::from_name`]. [`RedrawHandler::handle_notify`] matches every variant, so
/// every name `from_name` decodes has a decoder; `crates/wolf-core/tests/lua_contract.rs`
/// checks each name `init.lua` sends against it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LuaNotification {
    /// [`CURRENT_FILE_EVENT`].
    CurrentFile,
    /// [`BUFFERS_EVENT`].
    Buffers,
    /// [`FULL_WIDTH_EVENT`].
    FullWidth,
    /// [`ACTIVE_WIN_EVENT`].
    ActiveWin,
    /// [`TABPAGE_EVENT`].
    Tabpage,
    /// [`LAYOUT_EVENT`].
    Layout,
    /// [`COMMAND_EVENT`].
    Command,
    /// [`CWD_EVENT`].
    Cwd,
    /// [`THEME_EVENT`].
    Theme,
    /// [`PREVIEW_EVENT`].
    Preview,
    /// [`MARKDOWN_DIRTY_EVENT`].
    MarkdownDirty,
    /// [`MARKDOWN_CURSOR_EVENT`].
    MarkdownCursor,
    /// [`TAB_CWDS_EVENT`].
    TabCwds,
    /// [`OPEN_FILES_EVENT`].
    OpenFiles,
    /// [`FS_CHANGED_EVENT`].
    FsChanged,
    /// [`TERMINAL_WIPED_EVENT`].
    TerminalWiped,
    /// [`TERMINAL_OPEN_EVENT`].
    TerminalOpen,
    /// [`TERMINAL_SPLIT_EVENT`].
    TerminalSplit,
    /// [`WAIT_ENDED_EVENT`].
    WaitEnded,
}

impl LuaNotification {
    /// The notification named `name`, or `None` for a name core does not decode.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            CURRENT_FILE_EVENT => Some(Self::CurrentFile),
            BUFFERS_EVENT => Some(Self::Buffers),
            FULL_WIDTH_EVENT => Some(Self::FullWidth),
            ACTIVE_WIN_EVENT => Some(Self::ActiveWin),
            TABPAGE_EVENT => Some(Self::Tabpage),
            LAYOUT_EVENT => Some(Self::Layout),
            COMMAND_EVENT => Some(Self::Command),
            CWD_EVENT => Some(Self::Cwd),
            THEME_EVENT => Some(Self::Theme),
            PREVIEW_EVENT => Some(Self::Preview),
            MARKDOWN_DIRTY_EVENT => Some(Self::MarkdownDirty),
            MARKDOWN_CURSOR_EVENT => Some(Self::MarkdownCursor),
            TAB_CWDS_EVENT => Some(Self::TabCwds),
            OPEN_FILES_EVENT => Some(Self::OpenFiles),
            FS_CHANGED_EVENT => Some(Self::FsChanged),
            TERMINAL_WIPED_EVENT => Some(Self::TerminalWiped),
            TERMINAL_OPEN_EVENT => Some(Self::TerminalOpen),
            TERMINAL_SPLIT_EVENT => Some(Self::TerminalSplit),
            WAIT_ENDED_EVENT => Some(Self::WaitEnded),
            _ => None,
        }
    }
}

/// A request `runtime/nvim/init.lua` sends core, decoded from its name by
/// [`LuaRequest::from_name`]. [`RedrawHandler::handle_request`] answers every variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LuaRequest {
    /// [`BARRIER_REQUEST`].
    Barrier,
    /// [`WAIT_LIVE_REQUEST`].
    WaitLive,
}

impl LuaRequest {
    /// The request named `name`, or `None` for a name core does not answer.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            BARRIER_REQUEST => Some(Self::Barrier),
            WAIT_LIVE_REQUEST => Some(Self::WaitLive),
            _ => None,
        }
    }
}

/// `nvim-rs` [`Handler`] that applies redraw batches to a [`SharedSnapshot`].
#[derive(Clone)]
pub struct RedrawHandler {
    snapshot: SharedSnapshot,
    intents: IntentQueue,
    commands: CommandQueue,
    cwd: TrackedCwd,
    recency: RecencyWriter,
    nav_history: NavHistoryCell,
    search_registry: Arc<crate::files::SearchRegistry>,
    terminals: Arc<TerminalRegistry>,
    waits: WaitRegistry,
    wake: WakeFn,
    /// Async because [`RedrawFold::apply`] awaits the write lock. A restart's clone of the
    /// handler shares it, once the dead process's loop has ended.
    fold: Arc<tokio::sync::Mutex<RedrawFold>>,
    /// The real path of each buffer name the last `wolf_open_files` carried, keyed by the name.
    real_paths: Arc<Mutex<HashMap<String, PathBuf>>>,
    /// The preview's code-block highlights, which a colour change drops.
    highlight_cache: HighlightCache,
}

impl RedrawHandler {
    /// Creates a handler writing into `snapshot`, pushing layout intents onto
    /// `intents`, pushing user-triggered commands onto `commands`, tracking nvim's
    /// cwd into `cwd` (handing each directory change to `recency`, the core's recency writer),
    /// folding per-pane navigation targets into `nav_history`, routing
    /// `wolf_fs_changed` events into `search_registry`, pushing the editor's colours and
    /// placeholder wipes into `terminals`, ending and checking the waits in `waits`, and waking
    /// via `wake`. The handler owns the preview's code-block highlight cache, which it drops at a
    /// colour change.
    // One parameter per sibling cell the handler folds into; bundling them into a
    // struct would just rename the same things.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub(crate) fn new(
        snapshot: SharedSnapshot,
        intents: IntentQueue,
        commands: CommandQueue,
        cwd: TrackedCwd,
        recency: RecencyWriter,
        nav_history: NavHistoryCell,
        search_registry: Arc<crate::files::SearchRegistry>,
        terminals: Arc<TerminalRegistry>,
        waits: WaitRegistry,
        wake: WakeFn,
    ) -> Self {
        let fold = Arc::new(tokio::sync::Mutex::new(RedrawFold::new(snapshot.clone())));
        Self {
            fold,
            snapshot,
            intents,
            commands,
            cwd,
            recency,
            nav_history,
            search_registry,
            terminals,
            waits,
            wake,
            real_paths: Arc::default(),
            highlight_cache: HighlightCache::default(),
        }
    }

    /// The core's wait registry, shared with this handler.
    pub(crate) fn waits(&self) -> WaitRegistry {
        self.waits.clone()
    }

    /// The core's cache of the preview's code-block highlights, which this handler drops.
    pub(crate) fn highlight_cache(&self) -> HighlightCache {
        self.highlight_cache.clone()
    }
}

/// The real path of the buffer name `name`, `None` for an empty one: taken from `carried`, the
/// real paths of the `wolf_open_files` being applied, else moved from `known`, those of the
/// notification before it, else resolved by [`std::fs::canonicalize`], falling back to `name`
/// itself. Either way it ends in `carried`.
fn real_path(
    name: &str,
    known: &mut HashMap<String, PathBuf>,
    carried: &mut HashMap<String, PathBuf>,
) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if let Some(path) = carried.get(name) {
        return Some(path.clone());
    }
    // A name that fails to resolve is kept unresolved: Neovim names it by its directory's real path.
    // See notes/crates/wolf-core/src/redraw.rs.md#open-file-real-paths
    let path = known
        .remove(name)
        .unwrap_or_else(|| std::fs::canonicalize(name).unwrap_or_else(|_| PathBuf::from(name)));
    carried.insert(name.to_owned(), path.clone());
    Some(path)
}

/// The wait ids in `value`, an array of integers; anything else is skipped.
fn wait_ids(value: Option<&Value>) -> Vec<u64> {
    value
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
}

#[async_trait]
impl Handler for RedrawHandler {
    type Writer = Compat<ChildStdin>;

    async fn handle_notify(&self, name: String, args: Vec<Value>, _neovim: Neovim<Self::Writer>) {
        if name == "redraw" {
            let outcome = self.fold.lock().await.apply(args).await;
            if !outcome.closed_wins.is_empty() {
                self.nav_history.lock().prune_many(&outcome.closed_wins);
            }
            // Pushed after the snapshot lock dropped, which no session lock may nest in.
            if let Some(defaults) = outcome.defaults {
                self.terminals.set_default_colours(defaults.fg, defaults.bg);
                self.highlight_cache.set_default_colours(defaults);
            }
            if outcome.flushed {
                (self.wake)();
            }
            return;
        }
        let Some(notification) = LuaNotification::from_name(&name) else {
            return;
        };
        match notification {
            LuaNotification::CurrentFile => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_current_file` changed it.
                if self.apply_current_file(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::Buffers => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_buffers` changed it.
                if self.apply_buffers(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::TabCwds => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_tab_cwds` changed it.
                if self.apply_tab_cwds(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::OpenFiles => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_open_files` changed it.
                if self.apply_open_files(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::FullWidth => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_full_width` changed it.
                if self.apply_full_width(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::ActiveWin => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_active_win` changed it.
                if self.apply_active_win(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::Tabpage => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_tabpage` changed it.
                if self.apply_tabpage(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::Layout => {
                // Out-of-band, no `seq` bump: queue under a brief Mutex, never the snapshot lock, and
                // wake the front-end to drain it.
                if let Some(intent) = args.first().and_then(LayoutIntent::from_payload) {
                    self.intents.lock().push_back(intent);
                }
                (self.wake)();
            }
            LuaNotification::Command => {
                // Out-of-band, no `seq` bump: queue under a brief Mutex, never the snapshot lock, and
                // wake the front-end to drain it. An unknown id is dropped.
                if let Some(command) = args
                    .first()
                    .and_then(Value::as_str)
                    .and_then(Command::from_id)
                {
                    self.commands.lock().push_back(command);
                }
                (self.wake)();
            }
            LuaNotification::Theme => {
                self.highlight_cache.invalidate();
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_theme` changed it.
                if self.apply_theme(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::TerminalWiped => {
                // No snapshot write, no `seq` bump; wakes because `live_terminals` and
                // `terminal_frame` change once `on_wiped` has dropped the session.
                if let Some(id) = args.first().and_then(Value::as_u64).filter(|id| *id > 0) {
                    self.terminals.on_wiped(TerminalId(id));
                }
                (self.wake)();
            }
            LuaNotification::TerminalOpen => {
                // No snapshot write, no `seq` bump, no wake: the registry spawns and binds on the
                // runtime, and the bind's `wolf_buffers` emit wakes the front-end.
                if let Some(win) = args.first().and_then(ext_handle) {
                    self.terminals.open_in_window(win);
                }
            }
            LuaNotification::TerminalSplit => {
                // No snapshot write, no `seq` bump, no wake, as for `TERMINAL_OPEN_EVENT`.
                let id = args.first().and_then(Value::as_u64).filter(|id| *id > 0);
                let orientation = match args.get(1).and_then(Value::as_str) {
                    Some("h") => Some(SplitOrientation::Horizontal),
                    Some("v") => Some(SplitOrientation::Vertical),
                    _ => None,
                };
                if let (Some(id), Some(orientation)) = (id, orientation) {
                    self.terminals.split_session(TerminalId(id), orientation);
                }
            }
            LuaNotification::Preview => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_previews` changed it.
                if self.apply_previews(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::MarkdownDirty => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_markdown_dirty` changed it.
                if self.apply_markdown_dirty(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::MarkdownCursor => {
                // Not a redraw frame, so no `seq` bump; wakes only when `apply_markdown_cursor` changed it.
                if self.apply_markdown_cursor(args).await {
                    (self.wake)();
                }
            }
            LuaNotification::FsChanged => {
                // Not render state: no lock, no `seq`, no wake; a rescan that swaps wakes its session.
                // See notes/crates/wolf-core/src/redraw.rs.md#fs-change-events
                if let Some(pair) = args.first().and_then(Value::as_array) {
                    let force = pair
                        .first()
                        .and_then(Value::as_str)
                        .is_some_and(|event| event != "BufWritePost");
                    if let Some(path) = pair.get(1).and_then(Value::as_str) {
                        let path =
                            std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
                        self.search_registry.notify_fs_changed(path, force);
                    }
                }
            }
            LuaNotification::Cwd => {
                // No wake: the `:cd` that fired this flushes a redraw after it, and that flush's
                // wake shows the new `live_cwd` to the front-ends.
                self.apply_cwd(args);
            }
            LuaNotification::WaitEnded => {
                let status = args
                    .get(1)
                    .and_then(Value::as_i64)
                    .and_then(|s| i32::try_from(s).ok())
                    .unwrap_or(1);
                for id in wait_ids(args.first()) {
                    self.waits.end(id, status);
                }
            }
        }
    }

    async fn handle_request(
        &self,
        name: String,
        args: Vec<Value>,
        _neovim: Neovim<Self::Writer>,
    ) -> Result<Value, Value> {
        match LuaRequest::from_name(&name) {
            Some(LuaRequest::Barrier) => Ok(Value::Nil),
            Some(LuaRequest::WaitLive) => {
                let live = self.waits.live(&wait_ids(args.first()));
                Ok(Value::Array(live.into_iter().map(Value::from).collect()))
            }
            None => Err(Value::from(format!("unknown request: {name}"))),
        }
    }
}

/// What one `redraw` notification did, for the handler to act on once no lock is held.
#[derive(Debug, Default)]
pub struct FoldOutcome {
    /// The notification carried `flush`, so the fold published and the front-end must wake.
    pub flushed: bool,
    /// The editor's default colours, when the notification set them.
    pub defaults: Option<DefaultColors>,
    /// The window handles of the grids a `win_close` removed, whose navigation histories
    /// are pruned.
    pub closed_wins: Vec<i64>,
}

/// The redraw handler's fold: a working [`Snapshot`] that only it reads, into which each
/// `redraw` notification is applied, published into the [`SharedSnapshot`] at `flush`.
///
/// Neovim may split one screen update across several notifications and only `flush` ends it,
/// so nothing a notification changes is visible to a reader before its `flush`.
pub struct RedrawFold {
    /// The published snapshot.
    shared: SharedSnapshot,
    /// The redraw state as the notifications so far left it. Its out-of-band facets are
    /// stale and never published.
    working: Snapshot,
}

impl RedrawFold {
    /// A fold publishing into `shared`, starting from what `shared` holds.
    #[must_use]
    pub fn new(shared: SharedSnapshot) -> Self {
        let working = shared.read().clone();
        Self { shared, working }
    }

    /// Applies one `redraw` notification's `batch` and, when it carries `flush`, publishes.
    ///
    /// A `win_close` cannot report the closed WINDOW handle (its payload is just the grid), so
    /// `win_close` resolves it from the working `windows` BEFORE removing the entry and pushes
    /// it onto [`FoldOutcome::closed_wins`], for the caller to prune those panes' histories.
    pub async fn apply(&mut self, batch: Vec<Value>) -> FoldOutcome {
        self.shared.catch_up(&mut self.working);
        let mut outcome = FoldOutcome::default();
        let mut defaults_set = false;

        for event in batch {
            let Value::Array(parts) = event else { continue };
            let mut it = parts.into_iter();
            let Some(Value::String(name)) = it.next() else {
                continue;
            };
            let Some(name) = name.into_str() else {
                continue;
            };
            defaults_set |= name == "default_colors_set";

            // The remaining items are one-or-more argument tuples, each an array.
            for call in it {
                let Value::Array(params) = call else { continue };
                if apply_event(&mut self.working, &name, params, &mut outcome.closed_wins) {
                    outcome.flushed = true;
                }
            }
        }

        if defaults_set {
            outcome.defaults = Some(self.working.highlights.defaults);
        }
        if outcome.flushed {
            self.publish().await;
        }
        outcome
    }

    /// Advances `seq` and swaps the working copy's redraw-borne fields into the published
    /// snapshot under one write lock, leaving the out-of-band facets alone.
    async fn publish(&mut self) {
        self.working.seq = self.working.seq.wrapping_add(1);
        // Cloned before the lock is taken, so the lock is held only for the swap.
        let grids = self.working.grids.clone();
        let windows = self.working.windows.clone();
        let highlights = self.working.highlights.clone();
        let mode_infos = self.working.mode_infos.clone();
        let cmdline = self.working.cmdline.clone();
        let pum = self.working.pum.clone();

        let mut snap = self.shared.write_async().await;
        // Under the guard, so no dismissal lands between this and the swap. One recorded during
        // the batch came from input that followed its events, so it applies after them.
        self.shared.apply_toast_dismissal(&mut self.working);
        snap.grids = grids;
        snap.windows = windows;
        snap.highlights = highlights;
        snap.cursor = self.working.cursor;
        snap.mode_infos = mode_infos;
        snap.cmdline = cmdline;
        snap.pum = pum;
        snap.toast = self.working.toast.clone();
        snap.seq = self.working.seq;
    }
}

impl RedrawHandler {
    /// Applies a `wolf_current_file` notification: sets the snapshot's
    /// `current_file` to the canonicalized active-buffer path (or `None` for an
    /// unnamed buffer) and its `current_filetype` to the reported `vim.bo.filetype`
    /// (or empty).
    ///
    /// The first argument is `expand('%:p')`. An empty string (unnamed buffer)
    /// maps to `None`; otherwise the path is canonicalized to match the
    /// canonical paths the file picker emits, falling back to the raw path if
    /// canonicalization fails (e.g. the file no longer exists). The second
    /// argument is `vim.bo.filetype`; the autocmd also fires on `FileType` so the
    /// filetype tracks the active buffer. A missing 2nd arg maps to the empty
    /// string (unknown filetype), which drives [`Snapshot::is_markdown_active`] to
    /// `false`.
    ///
    /// The third argument is a boolean: whether the active buffer is a PREVIEW
    /// buffer (it carries `b:wolf_preview_source`). A missing 3rd arg maps to
    /// `false`, which drives [`Snapshot::is_preview_active`] to `false`.
    ///
    /// The fourth argument is a boolean: whether the active buffer is in
    /// FULL-WIDTH mode (it carries a truthy `b:wolf_full_width`; for a preview
    /// scratch this is the SOURCE buffer's flag). A missing 4th arg maps to
    /// `false`, which drives [`Snapshot::is_full_width_active`] to `false`.
    ///
    /// Returns whether it changed the snapshot, through
    /// [`publish_changed`](SharedSnapshot::publish_changed), so the caller wakes only on a change.
    async fn apply_current_file(&self, args: Vec<Value>) -> bool {
        let target: Option<PathBuf> = match args.first().and_then(Value::as_str) {
            Some(p) if !p.is_empty() => {
                Some(std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p)))
            }
            _ => None,
        };
        let filetype = args
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let is_preview = args.get(2).and_then(Value::as_bool).unwrap_or(false);
        let is_full_width = args.get(3).and_then(Value::as_bool).unwrap_or(false);

        self.snapshot
            .publish_changed(
                |snap| {
                    snap.current_file == target
                        && snap.current_filetype == filetype
                        && snap.current_is_preview == is_preview
                        && snap.current_is_full_width == is_full_width
                },
                |snap| {
                    snap.current_file = target.clone();
                    snap.current_filetype = filetype.clone();
                    snap.current_is_preview = is_preview;
                    snap.current_is_full_width = is_full_width;
                },
            )
            .await
    }

    /// Applies a `wolf_preview` notification: WHOLESALE-REPLACES the snapshot's
    /// per-preview-window source map ([`Snapshot::previews`]) with the reported
    /// set.
    ///
    /// The single argument is a msgpack array of
    /// `[preview_win, source_bufnr, source_abs_path, source_full_width]` tuples, one
    /// per window showing a `b:wolf_preview_source` scratch buffer. Each
    /// `preview_win` / `source_bufnr` decodes via [`ext_handle`] (a plain integer, or
    /// defensively a msgpack-`Ext`-wrapped integer); each `source_abs_path` is the
    /// absolute path of the source Markdown file; each `source_full_width` is the
    /// SOURCE buffer's `b:wolf_full_width` flag (a missing 4th element maps to
    /// `false`). A tuple missing either handle is SKIPPED.
    ///
    /// The new map is built in full BEFORE the write guard is taken, then assigned
    /// wholesale, which drops any closed preview windows. Returns whether it changed the
    /// snapshot, through [`publish_changed`](SharedSnapshot::publish_changed), so the caller
    /// wakes only on a change.
    async fn apply_previews(&self, args: Vec<Value>) -> bool {
        let mut map: HashMap<i64, PreviewInfo> = HashMap::new();
        if let Some(entries) = args.first().and_then(Value::as_array) {
            for entry in entries {
                let Some(entry) = entry.as_array() else {
                    continue;
                };
                let Some(win) = entry.first().and_then(ext_handle) else {
                    continue;
                };
                let Some(source_bufnr) = entry.get(1).and_then(ext_handle) else {
                    continue;
                };
                let source_path = entry
                    .get(2)
                    .and_then(Value::as_str)
                    .map(PathBuf::from)
                    .unwrap_or_default();
                let source_full_width = entry.get(3).and_then(Value::as_bool).unwrap_or(false);
                map.insert(
                    win,
                    PreviewInfo {
                        source_bufnr,
                        source_path,
                        source_full_width,
                    },
                );
            }
        }

        self.snapshot
            .publish_changed(
                |snap| snap.previews == map,
                |snap| {
                    snap.previews = map.clone();
                    // The nav target joins both maps and either notification can complete it, so
                    // fold here as well as in `apply_buffers`.
                    self.fold_nav_targets(snap);
                },
            )
            .await
    }

    /// Folds one derived [`NavTarget`](crate::nav_history::NavTarget) per window
    /// into the sibling [`NavHistoryCell`], from the CURRENT snapshot state.
    ///
    /// Called at the tail of BOTH [`apply_buffers`](Self::apply_buffers) and
    /// [`apply_previews`](Self::apply_previews), under the snapshot write guard,
    /// because the derived target joins [`Snapshot::win_buffers`] and
    /// [`Snapshot::previews`] and either notification can complete a transition.
    ///
    /// The candidate windows are the UNION of the two maps' keys, materialized
    /// into a local `Vec` BEFORE the nav mutex is taken (so no `MutexGuard` is ever
    /// a `for`/`match` scrutinee — `clippy::significant_drop_in_scrutinee`). A
    /// window in NEITHER map is simply not in the union: **no entry, no push, no
    /// prune** — the locked rule realized structurally, which is what makes the two
    /// notifications' arrival order irrelevant during a preview transition. A window
    /// whose [`WinBuffer::terminal`] is set is a terminal pane and is PRUNED, so a window
    /// that becomes one through `:terminal` loses its stack.
    ///
    /// There is NO `.await` in this function, so `clippy::await_holding_lock` does
    /// not fire (mirroring the note on `apply_buffers`); the mutex is taken after
    /// the snapshot lock and released before returning, and the `WolfCore` side
    /// never takes them together, so there is no lock-order cycle.
    fn fold_nav_targets(&self, snap: &Snapshot) {
        let mut wins: Vec<i64> = snap.win_buffers.keys().copied().collect();
        wins.extend(
            snap.previews
                .keys()
                .copied()
                .filter(|w| !snap.win_buffers.contains_key(w)),
        );
        if wins.is_empty() {
            return;
        }

        let mut hist = self.nav_history.lock();
        for win in wins {
            // A window that became a terminal pane drops its stack, so Back cannot wipe a session.
            if snap
                .win_buffers
                .get(&win)
                .is_some_and(|buf| buf.terminal.is_some())
            {
                hist.prune(win);
                continue;
            }
            // An empty source path means "no usable preview", not a preview of "".
            let preview_source = snap
                .previews
                .get(&win)
                .map(|p| p.source_path.as_path())
                .filter(|p| !p.as_os_str().is_empty());
            if let Some(target) =
                crate::nav_history::derive_target(snap.win_buffers.get(&win), preview_source)
            {
                hist.observe(win, target);
            }
        }
        // The mutex drops here; no `.await` was crossed.
    }

    /// Applies a `wolf_markdown_dirty` notification: UPSERTS the reported
    /// `[source_bufnr, changedtick]` into [`Snapshot::markdown_ticks`].
    ///
    /// The payload is a source buffer number (decoded via [`ext_handle`]) and its
    /// current `changedtick` (a `u64`). A payload missing either is dropped. The
    /// front-end joins a preview's `source_bufnr` to its tick to decide when to
    /// re-pull rendered HTML.
    ///
    /// Returns whether it changed the snapshot, through
    /// [`publish_changed`](SharedSnapshot::publish_changed), so the caller wakes only on a change.
    async fn apply_markdown_dirty(&self, args: Vec<Value>) -> bool {
        let Some(bufnr) = args.first().and_then(ext_handle) else {
            return false;
        };
        let Some(tick) = args.get(1).and_then(as_u64) else {
            return false;
        };
        self.snapshot
            .publish_changed(
                |snap| snap.markdown_ticks.get(&bufnr) == Some(&tick),
                |snap| {
                    snap.markdown_ticks.insert(bufnr, tick);
                },
            )
            .await
    }

    /// Applies a `wolf_markdown_cursor` notification: UPSERTS the reported
    /// `[source_bufnr, line, char_col]` triple into
    /// [`Snapshot::markdown_cursors`].
    ///
    /// The payload is a source buffer number (decoded via [`ext_handle`]), the
    /// 1-based cursor LINE (`line('.')`), and the 0-based CHARACTER column
    /// (`charcol('.') - 1` — a CHARACTER offset, NOT a byte offset). A payload
    /// missing any of the three is dropped. Each scalar saturates into a `u32`, so
    /// an absurd value can never truncate into a small one. The front-end joins a
    /// preview's `source_bufnr` to this position to scroll the corresponding
    /// `wl-{line}-{col}` marker into view.
    ///
    /// Returns whether it changed the snapshot, through
    /// [`publish_changed`](SharedSnapshot::publish_changed), so the caller wakes only on a change.
    async fn apply_markdown_cursor(&self, args: Vec<Value>) -> bool {
        let Some(bufnr) = args.first().and_then(ext_handle) else {
            return false;
        };
        let Some(line) = args.get(1).and_then(as_u64) else {
            return false;
        };
        let Some(col) = args.get(2).and_then(as_u64) else {
            return false;
        };
        let cursor = MarkdownCursor {
            line: u32::try_from(line).unwrap_or(u32::MAX),
            col: u32::try_from(col).unwrap_or(u32::MAX),
        };
        self.snapshot
            .publish_changed(
                |snap| snap.markdown_cursors.get(&bufnr) == Some(&cursor),
                |snap| {
                    snap.markdown_cursors.insert(bufnr, cursor);
                },
            )
            .await
    }

    /// Applies a `wolf_buffers` notification: WHOLESALE-REPLACES BOTH the
    /// snapshot's per-window buffer map ([`Snapshot::buffers`]) and the parallel
    /// [`Snapshot::win_buffers`] with the reported set, then folds the derived
    /// navigation targets.
    ///
    /// The single argument is a msgpack array of
    /// `[win_id, buf_path, bufnr, is_drawer, terminal_id]` tuples for ALL
    /// windows in the current tabpage (preview scratch panes are skipped emit-side). Each
    /// `win_id` decodes via [`ext_handle`] (a plain integer, or defensively a
    /// msgpack-`Ext`-wrapped integer); each `buf_path` is `nvim_buf_get_name(buf)` —
    /// absolute for a file buffer, empty for an unnamed one.
    ///
    /// The two maps are filled in the SAME pre-guard pass but by DELIBERATELY
    /// different rules:
    ///
    /// * [`Snapshot::buffers`] is UNCHANGED from before the tuple grew — a missing
    ///   or non-string element 2 is skipped, an EMPTY path is skipped (so unnamed
    ///   windows are ABSENT), and a non-empty path is canonicalized with a raw
    ///   fallback. Its only production consumer is
    ///   [`crate::api::WolfCore::pane_status`], which must not regress.
    /// * [`Snapshot::win_buffers`] gets an entry for EVERY tuple that decodes a
    ///   `win`, including unnamed windows (with `path: None`); it reuses the SAME
    ///   canonicalized value (never canonicalizing twice) and decodes `bufnr` via
    ///   [`ext_handle`] (defaulting `0`), `is_drawer` (defaulting `false`) and the
    ///   terminal session (a positive integer, anything else `None`). A legacy 2-element
    ///   tuple therefore yields `bufnr: 0`, `is_drawer` `false` and no session.
    ///
    /// Both maps are built in full BEFORE the write guard is taken (so no filesystem
    /// work happens under the lock, sidestepping
    /// `clippy::significant_drop_in_scrutinee`), then assigned wholesale, which drops any
    /// stale/closed windows. Returns whether it changed the snapshot, through
    /// [`publish_changed`](SharedSnapshot::publish_changed), so the caller wakes only on a change.
    async fn apply_buffers(&self, args: Vec<Value>) -> bool {
        let mut map: HashMap<i64, PathBuf> = HashMap::new();
        let mut win_map: HashMap<i64, WinBuffer> = HashMap::new();
        if let Some(pairs) = args.first().and_then(Value::as_array) {
            for pair in pairs {
                let Some(pair) = pair.as_array() else {
                    continue;
                };
                let Some(win) = pair.first().and_then(ext_handle) else {
                    continue;
                };
                // Canonicalize ONCE; both maps share the result.
                let canon: Option<PathBuf> = match pair.get(1).and_then(Value::as_str) {
                    Some(path) if !path.is_empty() => {
                        Some(std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path)))
                    }
                    _ => None,
                };
                if let Some(canon) = canon.clone() {
                    map.insert(win, canon);
                }
                win_map.insert(
                    win,
                    WinBuffer {
                        bufnr: pair.get(2).and_then(ext_handle).unwrap_or_default(),
                        path: canon,
                        is_drawer: pair.get(3).and_then(Value::as_bool).unwrap_or(false),
                        terminal: pair
                            .get(4)
                            .and_then(Value::as_u64)
                            .filter(|id| *id > 0)
                            .map(TerminalId),
                    },
                );
            }
        }

        self.snapshot
            .publish_changed(
                |snap| snap.buffers == map && snap.win_buffers == win_map,
                |snap| {
                    snap.buffers = map.clone();
                    snap.win_buffers = win_map.clone();
                    // The nav target joins both maps and either notification can complete it, so
                    // fold here as well as in `apply_previews`.
                    self.fold_nav_targets(snap);
                },
            )
            .await
    }

    /// Applies a `wolf_tab_cwds` notification: WHOLESALE-REPLACES the snapshot's
    /// per-tabpage tab-local cwd map ([`Snapshot::tab_cwds`]) with the reported
    /// set.
    ///
    /// The single argument is a msgpack array of `[tabpage_handle, cwd]` pairs for
    /// ALL tabpages. Each `tabpage_handle` decodes via [`ext_handle`] (a plain
    /// integer, or defensively a msgpack-`Ext`-wrapped integer); each `cwd` is
    /// `getcwd(-1, <number>)` (the tab-local cwd, falling back to the global cwd
    /// for a tab never `:tcd`'d). Empty paths are SKIPPED; non-empty paths are
    /// canonicalized (to match the canonical cwds/paths the rest of core keys on),
    /// falling back to the raw path if canonicalization fails.
    ///
    /// The new map is built in full BEFORE the write guard is taken (so no
    /// filesystem work happens under the lock, sidestepping
    /// `clippy::await_holding_lock`), then assigned wholesale, which drops any closed
    /// tabpages (a `TabClosed` cannot report the closed handle). Returns whether it changed
    /// the snapshot, through [`publish_changed`](SharedSnapshot::publish_changed), so the
    /// caller wakes only on a change.
    async fn apply_tab_cwds(&self, args: Vec<Value>) -> bool {
        let mut map: HashMap<i64, PathBuf> = HashMap::new();
        if let Some(pairs) = args.first().and_then(Value::as_array) {
            for pair in pairs {
                let Some(pair) = pair.as_array() else {
                    continue;
                };
                let Some(tp) = pair.first().and_then(ext_handle) else {
                    continue;
                };
                let Some(dir) = pair.get(1).and_then(Value::as_str) else {
                    continue;
                };
                if dir.is_empty() {
                    continue;
                }
                let canon = std::fs::canonicalize(dir).unwrap_or_else(|_| PathBuf::from(dir));
                map.insert(tp, canon);
            }
        }

        self.snapshot
            .publish_changed(
                |snap| snap.tab_cwds == map,
                |snap| snap.tab_cwds = map.clone(),
            )
            .await
    }

    /// Applies a `wolf_open_files` notification: WHOLESALE-REPLACES the snapshot's
    /// Tier-1 open-file mirror ([`Snapshot::open_files`]) with the reported set.
    ///
    /// The single argument is a msgpack array of `[tabpage_handle, active_path,
    /// files]` triples, one per tabpage. Each `tabpage_handle` decodes via
    /// [`ext_handle`]; `active_path` is the tabpage's active buffer's name (empty →
    /// `None`); `files` is an array of the file-backed (non-empty, non-preview)
    /// buffer names open in the tabpage. A triple missing its handle is SKIPPED.
    ///
    /// Each name becomes its real path through [`real_path`], to match the canonical paths the
    /// rest of core keys on. A name the previous notification carried keeps the real path
    /// resolved then, so a buffer is resolved once while it stays listed under one name, and
    /// again only once it is renamed or listed anew.
    ///
    /// Special buffers never arrive: the `init.lua` emitter drops every buffer whose
    /// `buftype` is set from `files` and reports an empty `active_path` for one,
    /// because the mirror is REPLAYED as `:edit` after a crash, and a scripted Neovim
    /// terminal's `term://` name replayed that way opens an empty buffer named after
    /// it in place of the terminal.
    ///
    /// The new map is built in full BEFORE the write guard is taken (so no
    /// filesystem work happens under the lock), then assigned wholesale, which drops any
    /// closed tabpages. Returns whether it changed the snapshot, through
    /// [`publish_changed`](SharedSnapshot::publish_changed), so the caller wakes only on a change.
    async fn apply_open_files(&self, args: Vec<Value>) -> bool {
        let mut map: HashMap<i64, TabFiles> = HashMap::new();
        {
            let mut known = self.real_paths.lock();
            let mut carried = HashMap::new();
            if let Some(triples) = args.first().and_then(Value::as_array) {
                for triple in triples {
                    let Some(triple) = triple.as_array() else {
                        continue;
                    };
                    let Some(tp) = triple.first().and_then(ext_handle) else {
                        continue;
                    };
                    let active = triple
                        .get(1)
                        .and_then(Value::as_str)
                        .and_then(|name| real_path(name, &mut known, &mut carried));
                    let files = triple
                        .get(2)
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .filter_map(|name| real_path(name, &mut known, &mut carried))
                                .collect()
                        })
                        .unwrap_or_default();
                    map.insert(tp, TabFiles { active, files });
                }
            }
            *known = carried;
        }

        self.snapshot
            .publish_changed(
                |snap| snap.open_files == map,
                |snap| snap.open_files = map.clone(),
            )
            .await
    }

    /// Applies a `wolf_full_width` notification: WHOLESALE-REPLACES the snapshot's
    /// per-window full-width map ([`Snapshot::full_width`]) with the reported set.
    ///
    /// The single argument is a msgpack array of `[win_id, full_width]` pairs for
    /// ALL windows in the current tabpage. Each `win_id` decodes via [`ext_handle`]
    /// (a plain integer, or defensively a msgpack-`Ext`-wrapped integer); each
    /// `full_width` is the window's buffer's `b:wolf_full_width` flag. A pair missing
    /// its handle is SKIPPED.
    ///
    /// The new map is built in full BEFORE the write guard is taken, then assigned
    /// wholesale, which drops any stale/closed windows. Returns whether it changed the
    /// snapshot, through [`publish_changed`](SharedSnapshot::publish_changed), so the caller
    /// wakes only on a change.
    async fn apply_full_width(&self, args: Vec<Value>) -> bool {
        let mut map: HashMap<i64, bool> = HashMap::new();
        if let Some(pairs) = args.first().and_then(Value::as_array) {
            for pair in pairs {
                let Some(pair) = pair.as_array() else {
                    continue;
                };
                let Some(win) = pair.first().and_then(ext_handle) else {
                    continue;
                };
                let full_width = pair.get(1).and_then(Value::as_bool).unwrap_or(false);
                map.insert(win, full_width);
            }
        }

        self.snapshot
            .publish_changed(
                |snap| snap.full_width == map,
                |snap| snap.full_width = map.clone(),
            )
            .await
    }

    /// Applies a `wolf_active_win` notification: sets the snapshot's `active_win`
    /// to the reported window handle.
    ///
    /// The first argument is `nvim_api_nvim_get_current_win()` from the `WinEnter`
    /// autocmd. It arrives as a plain integer (a Lua number) or, defensively, as a
    /// msgpack-`Ext`-wrapped integer; either decodes via [`ext_handle`]. A handle
    /// we cannot decode leaves `active_win` unchanged.
    ///
    /// Returns whether it changed the snapshot, through
    /// [`publish_changed`](SharedSnapshot::publish_changed), so the caller wakes only on a change.
    async fn apply_active_win(&self, args: Vec<Value>) -> bool {
        let Some(win) = args.first().and_then(ext_handle) else {
            return false;
        };
        self.snapshot
            .publish_changed(
                |snap| snap.active_win == Some(win),
                |snap| snap.active_win = Some(win),
            )
            .await
    }

    /// Applies a `wolf_tabpage` notification: stores the reported current
    /// TABPAGE handle in [`Snapshot::current_tabpage`].
    ///
    /// The first argument is `nvim_get_current_tabpage()` from the `TabEnter` /
    /// `TabNewEntered` autocmd (plus one initial emit at setup). It arrives as a
    /// plain integer or, defensively, as a msgpack-`Ext`-wrapped integer; either
    /// decodes via [`ext_handle`]. A handle we cannot decode leaves
    /// `current_tabpage` unchanged.
    ///
    /// Returns whether it changed the snapshot, through
    /// [`publish_changed`](SharedSnapshot::publish_changed), so the caller wakes only on a change.
    async fn apply_tabpage(&self, args: Vec<Value>) -> bool {
        let Some(tabpage) = args.first().and_then(ext_handle) else {
            return false;
        };
        self.snapshot
            .publish_changed(
                |snap| snap.current_tabpage == tabpage,
                |snap| snap.current_tabpage = tabpage,
            )
            .await
    }

    /// Applies a `wolf_theme` notification: stores the reported `WolfCursor` /
    /// `WolfTitlebar` colors in [`Snapshot::theme`], and pushes the cursor background and
    /// the sixteen terminal colours to the terminal sessions.
    ///
    /// The payload is twenty flat integers — `[cursor_fg, cursor_bg, titlebar_fg,
    /// titlebar_bg]`, then `g:terminal_color_0` to `_15` — each a packed `0xRRGGBB` color
    /// or `-1` for an unset channel (the `WolfTheme` autocmd in `runtime/nvim/init.lua`
    /// sends `h.fg or -1` etc.). A value is accepted only when it is a valid 24-bit
    /// color (`0..=0xFF_FFFF`); anything else — including the `-1` sentinel and
    /// a missing argument — maps to `None`.
    ///
    /// The args are parsed BEFORE the write lock is taken, so the guard is held
    /// only for the bare assignment, and it is dropped before the colours reach the
    /// sessions. The colours reach them whether or not the snapshot changed, since
    /// `TerminalRegistry::set_theme_colours` compares on its own. Returns whether it changed
    /// the snapshot, through [`publish_changed`](SharedSnapshot::publish_changed), so the
    /// caller wakes only on a change.
    async fn apply_theme(&self, args: Vec<Value>) -> bool {
        /// Maps one flat payload scalar to a color: in-range 24-bit values are
        /// colors; `-1` (and anything else) means unset.
        fn channel(v: Option<&Value>) -> Option<Rgb> {
            let v = v.and_then(Value::as_i64)?;
            if (0..=0x00FF_FFFF).contains(&v) {
                Some(Rgb::from_packed(v as u32))
            } else {
                None
            }
        }

        let theme = ThemeColors {
            cursor: ThemeGroup {
                fg: channel(args.first()),
                bg: channel(args.get(1)),
            },
            titlebar: ThemeGroup {
                fg: channel(args.get(2)),
                bg: channel(args.get(3)),
            },
        };
        let ansi: [Option<Rgb>; 16] = std::array::from_fn(|i| channel(args.get(4 + i)));

        let changed = self
            .snapshot
            .publish_changed(|snap| snap.theme == theme, |snap| snap.theme = theme)
            .await;
        // After the snapshot lock dropped, which no session lock may nest in.
        self.terminals.set_theme_colours(theme.cursor.bg, ansi);
        changed
    }

    /// Applies a `wolf_cwd` notification: stores the captive nvim's reported
    /// working directory in the sibling [`TrackedCwd`] cell.
    ///
    /// The first argument is `getcwd()` from the `WolfDir` `DirChanged` autocmd. A
    /// non-empty value is canonicalized (to match the canonical cwds the MRU cache
    /// keys on, falling back to the raw path if canonicalization fails) and stored;
    /// an empty/missing value leaves the tracked cwd unchanged. The canonicalize is
    /// done BEFORE taking the `RwLock` write guard, so the guard is held only for
    /// the bare assignment (never across filesystem work) — this also sidesteps
    /// `clippy::significant_drop_in_scrutinee`. This touches only the cwd cell, not
    /// the snapshot lock, and does NOT bump `seq` (cwd is not a redraw frame).
    ///
    /// The (already-canonical) target is then recorded into the always-on
    /// global recent-directories MRU, so every directory the user changes into with a
    /// typed `:cd` is moved-or-added to the top of the `folder_mru` table. A folder
    /// a front-end opens starts its Neovim there, and is recorded through
    /// [`crate::WolfCore::record_recent_dir`] instead. The record goes to the core's
    /// [`RecencyWriter`], which makes it off this handler, so a busy database holds back no
    /// notification behind it; it never bumps `seq` or wakes the front-end.
    ///
    /// The one-shot INITIAL `wolf_cwd` emit (the startup/launch cwd, before any
    /// real `:cd`) is flagged with a `true` second arg by `init.lua`. For that
    /// emit the tracked cwd cell is STILL updated (so `live_cwd` reflects nvim's
    /// working directory), but the record is skipped: the passive
    /// launch cwd is not a directory the user opened, so it must not pollute the
    /// recent-dirs MRU. Only genuine `DirChanged` events (unflagged) record.
    ///
    /// Per-tab cwd is not mirrored core-side into a state store: the
    /// front-end reads each tab's live cwd (via the FFI `cwd()` accessor) when it
    /// walks the whole window/tab tree at snapshot time.
    fn apply_cwd(&self, args: Vec<Value>) {
        let target: Option<PathBuf> = match args.first().and_then(Value::as_str) {
            Some(p) if !p.is_empty() => {
                Some(std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p)))
            }
            // Empty/missing: leave the tracked cwd unchanged.
            _ => None,
        };
        let is_initial = matches!(args.get(1).and_then(Value::as_bool), Some(true));
        if let Some(target) = target {
            *self.cwd.write() = Some(target.clone());
            // The passive launch/initial cwd is tracked (above) but never
            // recorded in the MRU — only real directory changes are.
            if is_initial {
                return;
            }
            self.recency.send(RecencyWrite::Dir(target));
        }
    }
}

/// Applies one redraw event tuple. Returns `true` only for `flush`.
///
/// Multigrid routing: `grid_resize`/`grid_clear`/`grid_line`/`grid_scroll`/
/// `grid_cursor_goto` carry their target grid id in `params[0]`; the window
/// events (`win_pos`/`win_viewport`/`win_hide`/`win_close`/`grid_destroy`)
/// carry it likewise.
///
/// The `ext_cmdline` / `ext_popupmenu` / `ext_messages` protocols are folded into
/// [`Snapshot::cmdline`] / [`Snapshot::pum`] / [`Snapshot::toast`]:
/// `cmdline_show`/`cmdline_pos`/`cmdline_hide`, `popupmenu_show`/
/// `popupmenu_select`/`popupmenu_hide`, `msg_show`/`msg_clear`/
/// `msg_history_show`.
///
/// Intentionally ignored (like `win_float_pos` — the surface is not rendered, or
/// the info is redundant under the current option set):
/// `win_float_pos` / `win_external_pos` / `msg_set_pos` (floats/external windows
/// are not rendered; message placement is handled natively);
/// `cmdline_special_char` (the `?`/`^R` insert-hint char, a known limitation);
/// `cmdline_block_show` / `cmdline_block_append` / `cmdline_block_hide`
/// (interactive `:function` blocks, a known limitation); `msg_showmode` /
/// `msg_showcmd` (showcmd off) / `msg_ruler` (ruler off).
///
/// `closed_wins` collects the nvim WINDOW handles of every `win_close`d grid (the
/// handle is only recoverable BEFORE the `snap.windows` entry is removed), so the
/// caller can prune those panes' navigation histories.
fn apply_event(
    snap: &mut Snapshot,
    name: &str,
    params: Vec<Value>,
    closed_wins: &mut Vec<i64>,
) -> bool {
    match name {
        "grid_resize" => grid_resize(snap, &params),
        "grid_clear" => grid_clear(snap, &params),
        "grid_line" => grid_line(snap, params),
        "grid_scroll" => grid_scroll(snap, &params),
        "grid_destroy" => grid_destroy(snap, &params),
        "hl_attr_define" => hl_attr_define(snap, params),
        "default_colors_set" => default_colors_set(snap, &params),
        "mode_info_set" => mode_info_set(snap, params),
        "mode_change" => mode_change(snap, &params),
        "grid_cursor_goto" => grid_cursor_goto(snap, &params),
        "win_pos" => win_pos(snap, &params),
        "win_viewport" => win_viewport(snap, &params),
        "win_hide" => win_hide(snap, &params),
        "win_close" => win_close(snap, &params, closed_wins),
        "cmdline_show" => cmdline_show(snap, &params),
        "cmdline_pos" => cmdline_pos(snap, &params),
        "cmdline_hide" => cmdline_hide(snap),
        "popupmenu_show" => popupmenu_show(snap, &params),
        "popupmenu_select" => popupmenu_select(snap, &params),
        "popupmenu_hide" => popupmenu_hide(snap),
        "msg_show" => msg_show(snap, params),
        "msg_clear" => msg_clear(snap),
        "msg_history_show" => msg_history_show(snap, params),
        "flush" => return true,
        _ => {}
    }
    false
}

fn as_u64(v: &Value) -> Option<u64> {
    v.as_u64()
}

fn as_i64(v: &Value) -> Option<i64> {
    v.as_i64()
}

/// Decodes a Neovim window/buffer handle, which `nvim-rs` delivers either as a
/// plain `Value::Integer` or as a `Value::Ext` whose payload is a msgpack-encoded
/// integer. Returns the handle as an `i64` (the same form used for
/// `nvim_set_current_win`/`nvim_win_close` later), or `None` if it is neither.
pub(crate) fn ext_handle(v: &Value) -> Option<i64> {
    match v {
        Value::Integer(_) => v.as_i64(),
        Value::Ext(_type, data) => {
            let mut bytes: &[u8] = data;
            rmpv::decode::read_value(&mut bytes)
                .ok()
                .and_then(|inner| inner.as_i64())
        }
        _ => None,
    }
}

/// The `seq` the next publish gives the working copy, which a change in this batch is
/// stamped with: the working copy's `seq` is the last published one.
fn next_seq(snap: &Snapshot) -> u64 {
    snap.seq.wrapping_add(1)
}

fn grid_resize(snap: &mut Snapshot, params: &[Value]) {
    // [grid, width, height]
    let (Some(grid), Some(width), Some(height)) = (
        params.first().and_then(as_u64),
        params.get(1).and_then(as_u64),
        params.get(2).and_then(as_u64),
    ) else {
        return;
    };
    let version = next_seq(snap);
    let frame = snap.frame_mut(grid);
    frame.grid.resize(width as usize, height as usize);
    frame.touch(0..height as usize, version);
}

fn grid_clear(snap: &mut Snapshot, params: &[Value]) {
    // [grid]
    let Some(grid) = params.first().and_then(as_u64) else {
        return;
    };
    let version = next_seq(snap);
    // Drop quietly for an unknown grid (avoid materializing a phantom grid).
    if let Some(g) = snap.grids.get_mut(&grid).map(Arc::make_mut) {
        g.grid.clear();
        g.touch(0..g.grid.rows, version);
    }
}

fn grid_destroy(snap: &mut Snapshot, params: &[Value]) {
    // [grid]
    let Some(grid) = params.first().and_then(as_u64) else {
        return;
    };
    snap.grids.remove(&grid);
    snap.windows.remove(&grid);
}

fn grid_scroll(snap: &mut Snapshot, params: &[Value]) {
    // [grid, top, bot, left, right, rows, cols]
    let grid = params.first().and_then(as_u64);
    let top = params.get(1).and_then(as_u64);
    let bot = params.get(2).and_then(as_u64);
    let left = params.get(3).and_then(as_u64);
    let right = params.get(4).and_then(as_u64);
    let rows = params.get(5).and_then(as_i64);
    let (Some(grid), Some(top), Some(bot), Some(left), Some(right), Some(rows)) =
        (grid, top, bot, left, right, rows)
    else {
        return;
    };
    // A zero scroll changes nothing, so it must not copy a published frame or stamp a row.
    if rows == 0 {
        return;
    }
    let version = next_seq(snap);
    // Drop quietly for an unknown grid (avoid materializing a phantom grid).
    let Some(g) = snap.grids.get_mut(&grid).map(Arc::make_mut) else {
        return;
    };
    g.grid.scroll(
        top as usize,
        bot as usize,
        left as usize,
        right as usize,
        rows,
    );
    // The whole region, the rows Neovim repaints after the scroll included.
    g.touch(top as usize..bot as usize, version);
}

fn grid_line(snap: &mut Snapshot, params: Vec<Value>) {
    // [grid, row, col_start, cells, wrap]
    let mut it = params.into_iter();
    let Some(grid) = it.next().as_ref().and_then(as_u64) else {
        return;
    };
    let Some(row) = it.next().as_ref().and_then(as_u64) else {
        return;
    };
    let Some(col_start) = it.next().as_ref().and_then(as_u64) else {
        return;
    };
    let Some(Value::Array(cells)) = it.next() else {
        return;
    };

    let version = next_seq(snap);
    // Drop quietly for an unknown grid (avoid materializing a phantom grid).
    let Some(g) = snap.grids.get_mut(&grid).map(Arc::make_mut) else {
        return;
    };

    let row = row as usize;
    let mut col = col_start as usize;
    // Highlight id carries forward when a cell tuple omits it.
    let mut current_hl: u64 = 0;

    for cell in cells {
        let Value::Array(parts) = cell else { continue };
        // parts: [text] | [text, hl_id] | [text, hl_id, repeat]
        let text = match parts.first() {
            Some(Value::String(s)) => s.as_str().unwrap_or("").to_string(),
            _ => continue,
        };
        if let Some(hl) = parts.get(1).and_then(as_u64) {
            current_hl = hl;
        }
        // nvim emits `repeat` 0 (a `[" ", 0, 0]` clear-to-EOL cell) as a no-op; clamping it to 1
        // paints a space past the span that nvim never repaints.
        let repeat = parts.get(2).and_then(as_u64).unwrap_or(1);

        // nvim already emits a wide glyph's trailing half as an empty cell; synthesizing another
        // would shift the following cells right.
        for _ in 0..repeat {
            g.grid.set_cell(
                row,
                col,
                Cell {
                    text: text.clone(),
                    hl_id: current_hl,
                },
            );
            col += 1;
        }
    }
    g.touch(row..row + 1, version);
}

fn hl_attr_define(snap: &mut Snapshot, params: Vec<Value>) {
    // [id, rgb_attrs, cterm_attrs, info]
    let mut it = params.into_iter();
    let Some(id) = it.next().as_ref().and_then(as_u64) else {
        return;
    };
    let Some(Value::Map(rgb)) = it.next() else {
        return;
    };

    let mut attr = HlAttr::default();
    for (k, v) in rgb {
        let Some(key) = k.as_str() else { continue };
        match key {
            "foreground" => attr.fg = v.as_u64().map(|p| Rgb::from_packed(p as u32)),
            "background" => attr.bg = v.as_u64().map(|p| Rgb::from_packed(p as u32)),
            "special" => attr.special = v.as_u64().map(|p| Rgb::from_packed(p as u32)),
            "bold" => attr.bold = v.as_bool().unwrap_or(false),
            "italic" => attr.italic = v.as_bool().unwrap_or(false),
            "underline" => attr.underline = v.as_bool().unwrap_or(false),
            "undercurl" => attr.undercurl = v.as_bool().unwrap_or(false),
            "strikethrough" => attr.strikethrough = v.as_bool().unwrap_or(false),
            "reverse" => attr.reverse = v.as_bool().unwrap_or(false),
            _ => {}
        }
    }
    snap.highlights.define(id, attr);
}

fn default_colors_set(snap: &mut Snapshot, params: &[Value]) {
    // [rgb_fg, rgb_bg, rgb_sp, cterm_fg, cterm_bg]
    let fg = params.first().and_then(as_u64);
    let bg = params.get(1).and_then(as_u64);
    let sp = params.get(2).and_then(as_u64);
    snap.highlights.set_defaults(DefaultColors {
        fg: fg.map(|p| Rgb::from_packed(p as u32)),
        bg: bg.map(|p| Rgb::from_packed(p as u32)),
        special: sp.map(|p| Rgb::from_packed(p as u32)),
    });
    // Neovim leaves the repaint after new default colors to the UI, so every row changed.
    let version = next_seq(snap);
    for frame in snap.grids.values_mut().map(Arc::make_mut) {
        frame.touch(0..frame.grid.rows, version);
    }
}

fn mode_info_set(snap: &mut Snapshot, params: Vec<Value>) {
    // [cursor_style_enabled, mode_info_array]
    let mut it = params.into_iter();
    let _enabled = it.next();
    let Some(Value::Array(modes)) = it.next() else {
        return;
    };

    let mut infos = Vec::with_capacity(modes.len());
    for m in modes {
        let Value::Map(entries) = m else { continue };
        let mut info = ModeInfo::default();
        for (k, v) in entries {
            let Some(key) = k.as_str() else { continue };
            match key {
                "name" => {
                    if let Some(s) = v.as_str() {
                        info.name = s.to_string();
                    }
                }
                "cursor_shape" => {
                    info.shape = match v.as_str() {
                        Some("vertical") => CursorShape::Vertical,
                        Some("horizontal") => CursorShape::Horizontal,
                        _ => CursorShape::Block,
                    };
                }
                "cell_percentage" => {
                    info.cell_percentage = v.as_u64().map(|n| n as u32);
                }
                "attr_id" => {
                    info.attr_id = v.as_u64();
                }
                _ => {}
            }
        }
        infos.push(info);
    }
    snap.mode_infos = infos;
}

fn mode_change(snap: &mut Snapshot, params: &[Value]) {
    // [mode_name, mode_idx]
    if let Some(idx) = params.get(1).and_then(as_u64) {
        snap.cursor.mode_idx = idx as usize;
    }
}

fn grid_cursor_goto(snap: &mut Snapshot, params: &[Value]) {
    // [grid, row, col]
    let (Some(grid), Some(row), Some(col)) = (
        params.first().and_then(as_u64),
        params.get(1).and_then(as_u64),
        params.get(2).and_then(as_u64),
    ) else {
        return;
    };
    snap.cursor.grid = grid;
    snap.cursor.row = row as usize;
    snap.cursor.col = col as usize;
}

fn win_pos(snap: &mut Snapshot, params: &[Value]) {
    // [grid, win, start_row, start_col, width, height]
    let Some(grid) = params.first().and_then(as_u64) else {
        return;
    };
    let win = params.get(1).and_then(ext_handle).unwrap_or_default();
    let start_row = params.get(2).and_then(as_u64).unwrap_or_default() as usize;
    let start_col = params.get(3).and_then(as_u64).unwrap_or_default() as usize;
    let width = params.get(4).and_then(as_u64).unwrap_or_default() as usize;
    let height = params.get(5).and_then(as_u64).unwrap_or_default() as usize;

    let entry = snap.windows.entry(grid).or_insert_with(|| WinInfo {
        grid,
        ..WinInfo::default()
    });
    entry.grid = grid;
    entry.win = win;
    entry.start_row = start_row;
    entry.start_col = start_col;
    entry.width = width;
    entry.height = height;
    entry.hidden = false;
}

fn win_hide(snap: &mut Snapshot, params: &[Value]) {
    // [grid] — sent for each window of a tabpage being left. Drop the window so `windows` holds
    // only the current tabpage's; keep the grid, which nvim re-shows without a `grid_resize`.
    let Some(grid) = params.first().and_then(as_u64) else {
        return;
    };
    snap.windows.remove(&grid);
}

fn win_close(snap: &mut Snapshot, params: &[Value], closed_wins: &mut Vec<i64>) {
    // [grid] — also remove the grid, so this and `grid_destroy` agree in either order.
    let Some(grid) = params.first().and_then(as_u64) else {
        return;
    };
    // Collect the closed window's handle so its nav history is pruned after the batch.
    // See notes/crates/wolf-core/src/redraw.rs.md#orphaned-nav-history
    if let Some(win) = snap.windows.get(&grid).map(|w| w.win) {
        if win != 0 {
            closed_wins.push(win);
        }
    }
    snap.windows.remove(&grid);
    snap.grids.remove(&grid);
}

fn win_viewport(snap: &mut Snapshot, params: &[Value]) {
    // [grid, win, topline, botline, curline, curcol, line_count, ...]
    let Some(grid) = params.first().and_then(as_u64) else {
        return;
    };
    let win = params.get(1).and_then(ext_handle).unwrap_or_default();
    let viewport = Viewport {
        topline: params.get(2).and_then(as_u64).unwrap_or_default(),
        botline: params.get(3).and_then(as_u64).unwrap_or_default(),
        curline: params.get(4).and_then(as_u64).unwrap_or_default(),
        linecount: params.get(6).and_then(as_u64).unwrap_or_default(),
    };

    let entry = snap.windows.entry(grid).or_insert_with(|| WinInfo {
        grid,
        win,
        ..WinInfo::default()
    });
    if entry.win == 0 {
        entry.win = win;
    }
    entry.viewport = viewport;
}

/// Parses a redraw "content" value — a list of styled `[attr, text, ...]` tuples
/// — into `(text, attr_id)` pairs, tolerating BOTH chunk forms:
///
/// * `msg_show` / `msg_history_show`: `[attr_id, text_chunk, hl_id]` — `attr_id`
///   (`elem[0]`) is an integer highlight-attr id (resolved against the
///   [`HighlightTable`](crate::render::HighlightTable) like a cell).
/// * `cmdline_show`: `[attrs, text]` — `elem[0]` may be an ATTRS-DICT (a map)
///   rather than an int; in that case the attr id defaults to 0.
///
/// So `elem[0]` is read via [`Value::as_u64`] with a `0` fallback (covering the
/// map form), and `elem[1]` is the text. Tuples with no text are skipped.
fn parse_content_chunks(content: &Value) -> Vec<(String, u64)> {
    let Some(chunks) = content.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let Some(parts) = chunk.as_array() else {
            continue;
        };
        // elem[0]: attr id as an int; a map (cmdline attrs-dict form) → 0.
        let attr_id = parts.first().and_then(Value::as_u64).unwrap_or(0);
        // elem[1]: the text.
        let Some(text) = parts.get(1).and_then(Value::as_str) else {
            continue;
        };
        out.push((text.to_string(), attr_id));
    }
    out
}

/// Splits parsed `(text, attr_id)` chunks into visual lines, breaking each
/// chunk's text on `"\n"` (a message may embed newlines, e.g. multi-line
/// `nvim_echo`). Returns one `Vec<ToastChunk>` per line. An empty chunk list
/// yields no lines.
fn split_content_into_lines(chunks: Vec<(String, u64)>) -> Vec<Vec<ToastChunk>> {
    if chunks.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<Vec<ToastChunk>> = vec![Vec::new()];
    for (text, attr_id) in chunks {
        for (i, seg) in text.split('\n').enumerate() {
            if i > 0 {
                lines.push(Vec::new());
            }
            if !seg.is_empty() {
                if let Some(last) = lines.last_mut() {
                    last.push(ToastChunk {
                        text: seg.to_string(),
                        attr_id,
                    });
                }
            }
        }
    }
    lines
}

/// Appends `lines` to the LAST message in `messages`, fusing the first appended
/// line onto the message's last line (`:echon` semantics). Returns `false` when
/// there is no message to append to (the caller then pushes a fresh message).
fn append_lines_to_last(messages: &mut [Message], lines: Vec<Vec<ToastChunk>>) -> bool {
    let Some(last) = messages.last_mut() else {
        return false;
    };
    let mut it = lines.into_iter();
    if let Some(first) = it.next() {
        if let Some(last_line) = last.lines.last_mut() {
            last_line.extend(first);
        } else {
            last.lines.push(first);
        }
    }
    for line in it {
        last.lines.push(line);
    }
    true
}

fn cmdline_show(snap: &mut Snapshot, params: &[Value]) {
    // [content, pos, firstc, prompt, indent, level]
    let content = params
        .first()
        .map(parse_content_chunks)
        .unwrap_or_default()
        .into_iter()
        .map(|(text, attr_id)| CmdlineChunk { text, attr_id })
        .collect();
    let pos = params.get(1).and_then(as_u64).unwrap_or(0) as usize;
    let firstc = params
        .get(2)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let prompt = params
        .get(3)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let indent = params.get(4).and_then(as_u64).unwrap_or(0) as usize;
    let level = params.get(5).and_then(as_u64).unwrap_or(0) as u32;

    snap.cmdline = Cmdline {
        active: true,
        firstc,
        prompt,
        content,
        pos,
        indent,
        level,
    };

    // A prompt-style cmdline matching the stashed options line is the confirm re-prompting.
    // See notes/crates/wolf-core/src/redraw.rs.md#confirm-dialog-stash
    if let Some(pending) = snap.pending_confirm.take() {
        let is_reprompt = snap.cmdline.firstc.is_empty()
            && !snap.cmdline.prompt.is_empty()
            && snap.cmdline.prompt == pending.prompt;
        if is_reprompt {
            snap.toast.messages = pending.messages;
            snap.toast.visible = true;
        }
        // else: `pending` drops here — stash discarded, toast stays cleared.
    }
}

fn cmdline_pos(snap: &mut Snapshot, params: &[Value]) {
    // [pos, level]
    if let Some(pos) = params.first().and_then(as_u64) {
        snap.cmdline.pos = pos as usize;
    }
    if let Some(level) = params.get(1).and_then(as_u64) {
        snap.cmdline.level = level as u32;
    }
}

fn cmdline_hide(snap: &mut Snapshot) {
    // [level, abort]; any nesting level clears the one surface. A confirm toast is stashed, not
    // cleared. See notes/crates/wolf-core/src/redraw.rs.md#confirm-dialog-stash
    let prompt = snap.cmdline.prompt.clone();
    snap.cmdline = Cmdline::default();
    if snap.toast.is_prompt() {
        let messages = std::mem::take(&mut snap.toast.messages);
        snap.toast.visible = false;
        snap.pending_confirm = Some(PendingConfirm { messages, prompt });
    }
}

fn popupmenu_show(snap: &mut Snapshot, params: &[Value]) {
    // [items, selected, row, col, grid]; item [word, kind, menu, info]
    let items = params
        .first()
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let parts = item.as_array()?;
                    let field = |i: usize| {
                        parts
                            .get(i)
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string()
                    };
                    Some(PumItem {
                        word: field(0),
                        kind: field(1),
                        menu: field(2),
                        info: field(3),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    // `selected` is -1 for "no selection"; `grid` is -1 when anchored to the
    // command line — both need signed decoding.
    let selected = params.get(1).and_then(as_i64).unwrap_or(-1);
    let row = params.get(2).and_then(as_i64).unwrap_or(0);
    let col = params.get(3).and_then(as_i64).unwrap_or(0);
    let grid = params.get(4).and_then(as_i64).unwrap_or(0);

    snap.pum = Pum {
        visible: true,
        items,
        selected,
        row,
        col,
        grid,
    };
}

fn popupmenu_select(snap: &mut Snapshot, params: &[Value]) {
    // [selected]
    if let Some(selected) = params.first().and_then(as_i64) {
        snap.pum.selected = selected;
    }
}

fn popupmenu_hide(snap: &mut Snapshot) {
    // []
    snap.pum = Pum::default();
}

fn msg_show(snap: &mut Snapshot, params: Vec<Value>) {
    // A new message supersedes a stashed confirm, which a later `cmdline_show` must not
    // resurrect underneath it.
    snap.pending_confirm = None;
    // [kind, content, replace_last, history, append, id, trigger]
    let kind = params
        .first()
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    // 1. `search_count` (`[1/3]`) is suppressed entirely.
    if kind == "search_count" {
        return;
    }

    let chunks = params.get(1).map(parse_content_chunks).unwrap_or_default();
    let text_empty = chunks.iter().all(|(t, _)| t.is_empty());

    // 2. an `empty` message with no content clears the toast.
    if kind == "empty" && text_empty {
        snap.clear_toast();
        return;
    }

    let replace_last = params.get(2).and_then(Value::as_bool).unwrap_or(false);
    let append = params.get(4).and_then(Value::as_bool).unwrap_or(false);
    // Integer id only; a string/absent id is treated as 0 (no replace-by-id).
    let id = params.get(5).and_then(Value::as_i64).unwrap_or(0);

    let lines = split_content_into_lines(chunks);

    // 3/4. append onto the current message (`:echon`).
    if append && append_lines_to_last(&mut snap.toast.messages, lines.clone()) {
        snap.toast.visible = true;
        return;
    }

    // 5. replace the last message in place.
    if replace_last {
        if let Some(last) = snap.toast.messages.last_mut() {
            *last = Message { kind, id, lines };
            snap.toast.visible = true;
            return;
        }
    }

    // 6. replace an existing message sharing this (non-zero) id.
    if id != 0 {
        if let Some(existing) = snap.toast.messages.iter_mut().find(|m| m.id == id) {
            *existing = Message { kind, id, lines };
            snap.toast.visible = true;
            return;
        }
    }

    // 7. push a fresh message.
    snap.toast.messages.push(Message { kind, id, lines });
    snap.toast.visible = true;
}

fn msg_clear(snap: &mut Snapshot) {
    // []
    snap.clear_toast();
}

fn msg_history_show(snap: &mut Snapshot, params: Vec<Value>) {
    // A history render supersedes a stashed confirm, which a later `cmdline_show` must not
    // resurrect underneath it.
    snap.pending_confirm = None;
    // [entries, prev_cmd]; entry [kind, content, append]
    let Some(entries) = params.first().and_then(Value::as_array) else {
        return;
    };

    let mut messages: Vec<Message> = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(parts) = entry.as_array() else {
            continue;
        };
        let kind = parts
            .first()
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let chunks = parts.get(1).map(parse_content_chunks).unwrap_or_default();
        let append = parts.get(2).and_then(Value::as_bool).unwrap_or(false);
        let lines = split_content_into_lines(chunks);

        if append && append_lines_to_last(&mut messages, lines.clone()) {
            continue;
        }
        messages.push(Message { kind, id: 0, lines });
    }

    snap.toast.messages = messages;
    snap.toast.visible = true;
}

#[cfg(test)]
mod tests {
    //! Direct unit tests for the `msg_show` fold's less-observable branches
    //! (steps 4–6 of the fold in [`msg_show`]): `append`, `replace_last`, and
    //! id-match replacement. These cannot be uniquely triggered by real-nvim
    //! keystrokes (a single keystroke that produces a same-frame `replace_last`
    //! / `append` / id-match is not drivable headlessly), so they are exercised
    //! deterministically by feeding synthetic `msg_show`-shaped params straight
    //! through the fold. The real-nvim `tests/messages.rs` covers the observable
    //! push + clear-on-input paths.
    //!
    //! The [`RedrawFold`] tests order a toast dismissal against a batch's publish, which no
    //! real Neovim can order deterministically.

    use super::*;

    /// A message id used to pin id-match replacement (a named constant per the
    /// `mnd` lint's "no magic number >= 5" rule).
    const ID_TARGET: i64 = 42;
    /// A second, distinct message id that must be left untouched by an id-match
    /// replacement of [`ID_TARGET`].
    const ID_OTHER: i64 = 7;

    /// Builds a `msg_show` `content` value: one styled chunk `[attr_id, text,
    /// hl_id]` (the exact tuple order the fold parses via
    /// [`parse_content_chunks`]).
    fn content_one(text: &str) -> Value {
        Value::Array(vec![Value::Array(vec![
            Value::from(0u64),
            Value::from(text),
            Value::from(0u64),
        ])])
    }

    /// Builds `msg_show` params in nvim's exact tuple order:
    /// `[kind, content, replace_last, history, append, id, trigger]`.
    fn msg_show_params(
        kind: &str,
        text: &str,
        replace_last: bool,
        append: bool,
        id: i64,
    ) -> Vec<Value> {
        vec![
            Value::from(kind),
            content_one(text),
            Value::from(replace_last),
            Value::from(false), // history (ignored by the fold)
            Value::from(append),
            Value::from(id),
            Value::from(false), // trigger (unused)
        ]
    }

    /// Builds prompt-style `cmdline_show` params (empty content, empty `firstc`,
    /// the given `prompt`) — the shape a confirm()/input() prompt cmdline arrives
    /// in. Tuple order matches `fn cmdline_show`: `[content, pos, firstc, prompt,
    /// indent, level]`.
    fn cmdline_show_params(prompt: &str) -> Vec<Value> {
        vec![
            Value::Array(vec![]), // content: no chunks
            Value::from(0u64),    // pos
            Value::from(""),      // firstc: empty => prompt-style
            Value::from(prompt),  // prompt
            Value::from(0u64),    // indent
            Value::from(1u64),    // level
        ]
    }

    /// Flattens a message's lines into one newline-joined string of its chunk
    /// texts, for content assertions.
    fn message_text(msg: &Message) -> String {
        msg.lines
            .iter()
            .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Fold step 4: `append == true` fuses the new content onto the LAST line of
    /// the last message rather than starting a new message (`:echon` semantics).
    #[test]
    fn msg_show_append_fuses_onto_last_line() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "hello", false, false, 0),
        );
        msg_show(
            &mut snap,
            msg_show_params("echomsg", " world", false, true, 0),
        );

        assert_eq!(
            snap.toast.messages.len(),
            1,
            "append must fuse onto the existing message, not start a new one"
        );
        let msg = &snap.toast.messages[0];
        assert_eq!(
            msg.lines.len(),
            1,
            "the appended chunk fuses onto the last line (no new line)"
        );
        assert_eq!(message_text(msg), "hello world");
        assert!(snap.toast.visible, "an append keeps the toast visible");
    }

    /// Fold step 5: `replace_last == true` replaces the last message in place —
    /// the message count is unchanged and the content is the new text.
    #[test]
    fn msg_show_replace_last_updates_in_place() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "first", false, false, 0),
        );
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "second", true, false, 0),
        );

        assert_eq!(
            snap.toast.messages.len(),
            1,
            "replace_last must replace in place, not append"
        );
        assert_eq!(message_text(&snap.toast.messages[0]), "second");
        assert!(snap.toast.visible, "a replace keeps the toast visible");
    }

    /// Fold step 6: a new message whose integer `id` matches a visible message
    /// replaces THAT message (and leaves the others untouched).
    #[test]
    fn msg_show_matching_id_replaces_that_message() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "orig", false, false, ID_TARGET),
        );
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "other", false, false, ID_OTHER),
        );
        // A fresh message re-using ID_TARGET replaces the first message in place.
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "updated", false, false, ID_TARGET),
        );

        assert_eq!(
            snap.toast.messages.len(),
            2,
            "an id-match must replace the matching message, not append"
        );
        let text_for = |id: i64| {
            snap.toast
                .messages
                .iter()
                .find(|m| m.id == id)
                .map(message_text)
        };
        assert_eq!(
            text_for(ID_TARGET).as_deref(),
            Some("updated"),
            "the message sharing the id is replaced"
        );
        assert_eq!(
            text_for(ID_OTHER).as_deref(),
            Some("other"),
            "the non-matching message is left untouched"
        );
        assert!(snap.toast.visible, "an id-match keeps the toast visible");
    }

    /// `cmdline_hide` clears a lingering confirm PROMPT toast. A `confirm()`
    /// dialog's prompt arrives as a `msg_show` kind `"confirm"` (into `toast`),
    /// while its options line rides `cmdline`; when the dialog resolves Neovim
    /// emits ONLY `cmdline_hide` (never `msg_clear`), so the fold must clear the
    /// prompt toast here or it lingers forever.
    #[test]
    fn cmdline_hide_clears_a_confirm_prompt_toast() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("confirm", "Choose", false, false, 0),
        );
        assert!(
            snap.toast.is_prompt(),
            "a `confirm` kind message is a prompt toast"
        );
        assert!(snap.toast.visible, "the prompt toast should be visible");

        cmdline_hide(&mut snap);

        assert!(
            !snap.toast.visible,
            "cmdline_hide must clear the resolved confirm prompt toast"
        );
        assert!(
            !snap.toast.is_prompt(),
            "no lingering confirm prompt should remain after the hide"
        );
        assert!(
            snap.toast.messages.is_empty(),
            "the cleared prompt toast should hold no messages"
        );
    }

    /// `cmdline_hide` leaves a NON-prompt toast intact — the load-bearing guard
    /// against over-clearing. An `echomsg` toast (kind not `"confirm"`) must
    /// survive an unrelated `cmdline_hide` unchanged.
    #[test]
    fn cmdline_hide_leaves_a_non_prompt_toast_intact() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "hello", false, false, 0),
        );
        assert!(snap.toast.visible, "the echomsg toast should be visible");
        let before_len = snap.toast.messages.len();

        cmdline_hide(&mut snap);

        assert!(
            snap.toast.visible,
            "a non-prompt toast must survive an unrelated cmdline_hide"
        );
        assert_eq!(
            snap.toast.messages.len(),
            before_len,
            "the surviving toast's message count is unchanged"
        );
        assert_eq!(
            message_text(&snap.toast.messages[0]),
            "hello",
            "the surviving toast's content is unchanged"
        );
    }

    /// Stash-then-restore: a confirm prompt hidden on `cmdline_hide` (stashed
    /// into `pending_confirm`) is RESTORED when the dialog re-prompts with the
    /// SAME options-line prompt (the invalid-key path — Neovim re-prompts in a
    /// later flush after a non-answering key).
    #[test]
    fn cmdline_show_matching_reprompt_restores_stashed_confirm() {
        const OPTIONS_PROMPT: &str = "[y]es, (n)o: ";

        let mut snap = Snapshot::default();
        // The options line arrives as a prompt-style cmdline; the prompt text as
        // a `confirm` toast.
        cmdline_show(&mut snap, &cmdline_show_params(OPTIONS_PROMPT));
        msg_show(
            &mut snap,
            msg_show_params("confirm", "Choose", false, false, 0),
        );

        // The dialog "resolves" (from the fold's view) on cmdline_hide: the toast
        // is hidden and its messages are stashed pending a possible re-prompt.
        cmdline_hide(&mut snap);
        assert!(
            !snap.toast.visible,
            "cmdline_hide hides the confirm toast immediately"
        );
        assert!(
            snap.pending_confirm.is_some(),
            "the hidden confirm messages are stashed pending a re-prompt"
        );

        // The SAME options prompt re-appears (invalid key => nvim re-prompts).
        cmdline_show(&mut snap, &cmdline_show_params(OPTIONS_PROMPT));

        assert!(
            snap.toast.visible,
            "a matching re-prompt restores the stashed confirm toast"
        );
        assert!(
            snap.toast.is_prompt(),
            "the restored toast is again a confirm prompt"
        );
        assert!(
            snap.pending_confirm.is_none(),
            "a consumed stash is cleared after restore"
        );
        assert_eq!(
            message_text(&snap.toast.messages[0]),
            "Choose",
            "the restored toast carries the original prompt text"
        );
    }

    /// Staleness guard: a stashed confirm is DROPPED (not restored) when the next
    /// prompt-style `cmdline_show` carries a DIFFERENT prompt — e.g. the confirm
    /// resolved and an unrelated `input("Name: ")` prompt followed.
    #[test]
    fn cmdline_show_nonmatching_prompt_drops_stashed_confirm() {
        let mut snap = Snapshot::default();
        cmdline_show(&mut snap, &cmdline_show_params("[y]es, (n)o: "));
        msg_show(
            &mut snap,
            msg_show_params("confirm", "Choose", false, false, 0),
        );
        cmdline_hide(&mut snap);
        assert!(
            snap.pending_confirm.is_some(),
            "the confirm messages are stashed on hide"
        );

        // A DIFFERENT prompt appears: the stash is stale and must be discarded.
        cmdline_show(&mut snap, &cmdline_show_params("Name: "));

        assert!(
            !snap.toast.visible,
            "a non-matching prompt must not restore the stale confirm toast"
        );
        assert!(
            !snap.toast.is_prompt(),
            "no confirm prompt should remain after a non-matching cmdline_show"
        );
        assert!(
            snap.pending_confirm.is_none(),
            "the stale stash is dropped on a non-matching prompt"
        );
        assert!(
            snap.toast.messages.is_empty(),
            "the dropped confirm leaves no toast messages"
        );
    }

    /// The options line a `confirm()` prompt shows on the command line.
    const CONFIRM_OPTIONS: &str = "[O]K, (L)oad File: ";
    /// The width of the [`fold_fixture`]'s snapshot.
    const FIXTURE_COLS: usize = 80;
    /// The height of the [`fold_fixture`]'s snapshot.
    const FIXTURE_ROWS: usize = 24;

    /// A current-thread runtime, a published snapshot and a fold publishing into it.
    fn fold_fixture() -> (tokio::runtime::Runtime, SharedSnapshot, RedrawFold) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("current-thread runtime");
        let shared = SharedSnapshot::new(FIXTURE_COLS, FIXTURE_ROWS);
        let fold = RedrawFold::new(shared.clone());
        (rt, shared, fold)
    }

    /// A clear recorded after a batch's catch-up and before its publish, while a toast shows,
    /// follows the batch's events, so it spares the `confirm` prompt they bring, as a clear after
    /// the batch does.
    #[test]
    fn a_clear_during_a_batch_spares_a_confirm_prompt_the_batch_brings() {
        let (rt, shared, mut fold) = fold_fixture();
        fold.shared.catch_up(&mut fold.working);
        msg_show(
            &mut fold.working,
            msg_show_params("confirm", "W12: changed", false, false, 0),
        );
        cmdline_show(&mut fold.working, &cmdline_show_params(CONFIRM_OPTIONS));
        msg_show(
            &mut shared.write(),
            msg_show_params("echo", "shown", false, false, 0),
        );
        assert!(
            shared.dismissable_toast_showing(),
            "premise: a dismissable toast shows when the clear is made"
        );
        rt.block_on(shared.clear_dismissable_toast());
        rt.block_on(fold.publish());

        let snap = shared.read();
        assert!(
            snap.toast.is_prompt(),
            "a clear during the batch must spare the batch's confirm prompt; the published \
             toast is {:?}",
            snap.toast
        );
        assert!(snap.toast.visible, "the confirm prompt must stay visible");
        assert_eq!(
            message_text(&snap.toast.messages[0]),
            "W12: changed",
            "the published prompt carries the batch's text"
        );
        assert_eq!(
            snap.cmdline.prompt, CONFIRM_OPTIONS,
            "the batch's options line publishes with its prompt"
        );
    }

    /// A clear recorded after a batch's catch-up and before its publish, while a toast shows,
    /// clears a non-prompt message the batch brings, so no later flush shows what the clear
    /// dismissed.
    #[test]
    fn a_clear_during_a_batch_clears_a_message_the_batch_brings() {
        let (rt, shared, mut fold) = fold_fixture();
        fold.shared.catch_up(&mut fold.working);
        msg_show(
            &mut fold.working,
            msg_show_params("echomsg", "stale", false, false, 0),
        );
        msg_show(
            &mut shared.write(),
            msg_show_params("echo", "shown", false, false, 0),
        );
        assert!(
            shared.dismissable_toast_showing(),
            "premise: a dismissable toast shows when the clear is made"
        );
        rt.block_on(shared.clear_dismissable_toast());
        rt.block_on(fold.publish());

        let snap = shared.read();
        assert!(
            !snap.toast.visible,
            "a clear during the batch must hide the batch's message; the published toast is {:?}",
            snap.toast
        );
        assert!(
            snap.toast.messages.is_empty(),
            "the cleared toast must hold no messages; it holds {:?}",
            snap.toast.messages
        );
    }

    /// A clear recorded before a batch, while a toast shows, precedes the batch's events, so a
    /// message the dismissing input brings survives it.
    #[test]
    fn a_clear_before_a_batch_spares_a_message_the_batch_brings() {
        let (rt, shared, mut fold) = fold_fixture();
        msg_show(
            &mut shared.write(),
            msg_show_params("echo", "shown", false, false, 0),
        );
        assert!(
            shared.dismissable_toast_showing(),
            "premise: a dismissable toast shows when the clear is made"
        );
        rt.block_on(shared.clear_dismissable_toast());
        let batch = vec![
            Value::Array(vec![
                Value::from("msg_show"),
                Value::Array(msg_show_params("echomsg", "fresh", false, false, 0)),
            ]),
            Value::Array(vec![Value::from("flush"), Value::Array(vec![])]),
        ];
        let outcome = rt.block_on(fold.apply(batch));
        assert!(
            outcome.flushed,
            "the batch carries `flush`, so it publishes"
        );

        let snap = shared.read();
        assert!(
            snap.toast.visible,
            "a clear before the batch must spare the batch's message; the published toast is \
             {:?}",
            snap.toast
        );
        assert_eq!(
            snap.toast
                .messages
                .iter()
                .map(message_text)
                .collect::<Vec<_>>(),
            ["fresh"],
            "the published toast carries the batch's message"
        );
    }
}

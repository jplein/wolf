//! `wolf-ffi` — the swift-bridge FFI surface over [`wolf_core`].
//!
//! This crate is the seam between the platform-agnostic Rust core and the macOS
//! (AppKit) front-end. It is built as a `staticlib` (the archive the `.app`
//! links, through the generated swift-bridge glue) and as an `rlib` (so the Rust
//! integration test in `tests/bridge_smoke.rs` can link and drive the same
//! surface headlessly, with no Swift present).
//!
//! ## Surface
//!
//! - [`WolfCoreHandle`] — an opaque, main-thread-only handle wrapping a
//!   `RefCell<Option<WolfCore>>`. [`WolfCore`](wolf_core::WolfCore) is not `Send`,
//!   so the handle and all its methods are used only on the AppKit main thread.
//! - [`FfiFrame`] — an opaque, per-frame snapshot of the active grid, with the
//!   highlight table already resolved in Rust (never re-resolved in Swift). Scalar
//!   accessors plus one flat [`FfiFrame::cells`] handoff (row-major).
//! - [`FfiTerminalFrame`] — an opaque handle on one terminal session's published
//!   frame, read row by row through [`FfiTerminalFrame::row_cells`]; the session calls
//!   are `WolfCoreHandle` methods named `terminal_*`, plus `open_terminal`,
//!   `bind_terminal`, `queue_bind_terminal`, `show_terminal`, `rename_terminal`,
//!   `new_terminal`, `resize_terminal`, `close_terminal` and `live_terminals`; `terminal_list` returns an
//!   [`FfiTerminalInfo`] per live terminal.
//! - [`FfiGridFrame`] — an opaque handle on one editor grid's published frame, taken in
//!   constant time; its rows are read through [`FfiGridFrame::row`], each an [`FfiGridRow`]
//!   of flat per-cell arrays, and its cursor through [`FfiGridFrame::cursor`].
//! - [`FfiKeyEvent`] — a transparent struct Swift fills from an `NSEvent`; mapped
//!   here into a [`wolf_core::KeyEvent`] so nvim notation stays the single source
//!   of truth in core.
//! - [`wolf_ffi_start`] / [`WolfCoreHandle::read_frame`] /
//!   [`WolfCoreHandle::send_key`] / [`WolfCoreHandle::resize`] /
//!   [`WolfCoreHandle::shutdown`].
//! - [`guarded`] — the panic guard each bridged function's body is one call of.
//!
//! ## Wake
//!
//! Core fires a [`WakeFn`](wolf_core::WakeFn) on each `flush`; the front-end must
//! marshal it onto the AppKit main thread (`DispatchQueue.main.async`) and trigger
//! a repaint. Rather than an `extern "Swift"` symbol — which a Rust-only
//! integration test could never resolve at link time — the wake is a globally
//! **registered** `extern "C"` function pointer ([`wolf_ffi_set_wake`]). Swift's
//! `WakeBridge` registers its dispatch-to-main thunk once at startup; the Rust
//! test never registers, so the wake is a harmless no-op there and the staticlib
//! and the rlib both link with no Swift runtime present.

// swift-bridge's expansion emits same-type raw-pointer casts into sibling items that a
// module-level allow cannot reach, so this one lint is allowed crate-wide.
#![allow(clippy::unnecessary_cast)]

mod app_state;
mod buffer_picker;
mod cell_shapes;
mod cmdline;
mod commands;
mod config;
mod core_handle;
mod discriminants;
mod file_search;
mod frame;
mod history;
mod open;
mod panes;
mod preview;
mod remote;
mod search;
mod terminal;
mod toast;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Deref;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use wolf_core::app_state as app;
use wolf_core::session::attach::Host;
use wolf_core::session::protocol::EndReply;
use wolf_core::session::registry::{self, RegistryError};
use wolf_core::session::remote::{Remote, RemoteError, Remotes};
use wolf_core::session::{find_session, list_sessions, SessionEnder, SessionListing};
use wolf_core::{
    project_directory, AppStateStore, BufInfo, ClientOptions, Command, CommandMru, CoreApi,
    CoreConfig, FileSearch, GridFrame, HighlightTable, OpenListener, OpenRequest, OpenTarget,
    OpenWait, PaletteWindow, Queued, RecentDirs, RecentFolder, ResolvedStyle, Rgb, SearchSession,
    SessionClient, SessionId, TabId, TakenCommand, TerminalFrame, WakeFn, WindowCommand, WindowId,
    WolfCore,
};

use discriminants::{
    command_kind, cursor_shape, flag, orientation, pane_kind, pane_ref, sidebar_mode,
    DISCRIMINANT_TABLES,
};

// Re-export the bridge's transparent structs so rlib consumers (the Rust tests) can name them;
// the opaque types and `wolf_ffi_start` are already crate-root `pub` items.
pub use ffi::{
    FfiColor, FfiDropTarget, FfiGridCursor, FfiGridSize, FfiKeyEvent, FfiMouseEvent, FfiPageMouse,
    FfiScrollEvent, FfiScrollRows, FfiViewport,
};

/// How long [`wolf_ffi_app_state_flush`] blocks waiting for the state writer
/// thread to drain everything pending.
const STATE_FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

// swift-bridge's expansion fails this crate's stricter lints; the allow is scoped to the bridge
// module so the hand-written glue is held to the normal bar.
#[allow(clippy::all, missing_docs, unused)]
#[swift_bridge::bridge]
mod ffi {
    // An RGB color plus a `set` flag, mirroring `Option<wolf_core::Rgb>` across
    // the bridge (`set = false` means "unset — use a fallback").
    #[swift_bridge(swift_repr = "struct")]
    struct FfiColor {
        // Packed `0x00RRGGBB`.
        rgb: u32,
        // Whether this color is set (vs. a fallback should apply).
        set: bool,
    }

    // A key event from Swift, mapped here into a `wolf_core::KeyEvent`. `kind` is a `mod kind`
    // discriminant; for a char key, `ch` is the already-shifted Unicode scalar.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiKeyEvent {
        kind: u8,
        ch: u32,
        fnum: u8,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
    }

    // A mouse event from Swift; `button`/`action` per `mod mouse_button`/`mod mouse_action`.
    // `grid` is the target window grid (>= 2 under ext_multigrid); `row`/`col` are grid-local.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiMouseEvent {
        button: u8,
        action: u8,
        grid: u64,
        row: u32,
        col: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    }

    // A press, drag or release over an edit-in-place page from Swift; `button`/`action` per
    // `mod mouse_button`/`mod mouse_action`, `clicks` the press's click count.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiPageMouse {
        button: u8,
        action: u8,
        clicks: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    }

    // A scroll event from Swift; `direction` per `mod scroll_dir`. `grid` is the target window
    // grid and `row`/`col` are grid-local.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiScrollEvent {
        direction: u8,
        grid: u64,
        row: u32,
        col: u32,
    }

    // A grid's size in cells, read without packing the grid.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiGridSize {
        cols: u16,
        rows: u16,
    }

    // A window's scroll state as nvim's `win_viewport` reports it: 0-based lines, `botline` one
    // past the last visible.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiViewport {
        topline: u64,
        botline: u64,
        curline: u64,
        linecount: u64,
    }

    // A window's document in screen rows, as `Snapshot.scroll_rows` holds it: the document's rows,
    // the rows above the window's first visible row and its height.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiScrollRows {
        total: u64,
        above: u64,
        height: u64,
    }

    // The cursor as an editor grid frame holds it: all 0 unless `visible`, which only the frame of
    // the cursor's grid sets. `shape` is per `mod cursor_shape`, the colours per `mod packed_color`.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiGridCursor {
        visible: bool,
        row: u16,
        col: u16,
        shape: u8,
        cell_percentage: u32,
        fill: u32,
        glyph: u32,
    }

    // A pane drag's drop target: all 0 unless `found`. `edge` is per `mod pane_edge`, and the
    // rectangle is the half of `pane` the dropped pane takes, in the pointer's coordinate space.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiDropTarget {
        found: bool,
        pane: u64,
        edge: u8,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    extern "Rust" {
        // Starts a session server inside the app, owned by the handle, which ends it with the tab:
        // a tab no session's own server holds. `init_lua` and `cwd` are paths; None on error.
        fn wolf_ffi_start_served(
            init_lua: String,
            cwd: String,
            cols: u16,
            rows: u16,
        ) -> Option<WolfCoreHandle>;
        // Attaches to the running session `session` as tab `tab_id`; the handle detaches when it
        // shuts down. No handle, logged, when the session does not answer or speaks another version.
        fn wolf_ffi_attach(session: String, tab_id: String) -> FfiAttach;
        // Attaches to session `session` on `machine`, through its broker's relay, as tab
        // `tab_id`. No handle, logged, when the machine or the session cannot be reached.
        fn wolf_ffi_attach_remote(machine: String, session: String, tab_id: String) -> FfiAttach;
    }

    extern "Rust" {
        type FfiAttach;

        // The attached handle, once; None when the attach failed.
        fn take_handle(&self) -> Option<WolfCoreHandle>;
        // Why the attach failed; "" when it attached.
        fn error(&self) -> String;
        // Whether the session's server speaks another protocol version, which a restart mends.
        fn other_version(&self) -> bool;
    }

    extern "Rust" {
        // Open Remote Folder: `path` checked on `machine`, then its session found or started
        // there. Waits on `ssh`; call it off the main thread once a window shows.
        fn wolf_ffi_remote_open(machine: String, path: String) -> FfiRemoteAnswer;
        // Starts session `session` on `machine` in `dir` when no server runs it. Waits on `ssh`;
        // call it off the main thread once a window shows.
        fn wolf_ffi_remote_ensure(machine: String, session: String, dir: String)
            -> FfiRemoteAnswer;
        // Whether a server runs session `session` on `machine`. Waits on `ssh`; call it off the
        // main thread once a window shows.
        fn wolf_ffi_remote_running(machine: String, session: String) -> FfiRemoteAnswer;
        // Every machine's recent folders, newest first; a vanished one of this machine left out.
        fn wolf_ffi_recent_folders() -> Vec<FfiRecentFolder>;
    }

    extern "Rust" {
        type FfiRemoteAnswer;

        // The directory, canonical on the machine: the folder opened, or the listed session's; ""
        // for neither.
        fn dir(&self) -> String;
        // The session, "" when none was opened or started.
        fn session(&self) -> String;
        // Whether the session is new, so it restored nothing.
        fn fresh(&self) -> bool;
        // Whether the machine's broker answered, `failed` included.
        fn reached(&self) -> bool;
        // Whether a server runs the session asked about.
        fn running(&self) -> bool;
        // Why it failed, as `ssh` or the broker said; "" on success.
        fn error(&self) -> String;
    }

    extern "Rust" {
        type FfiRecentFolder;

        // The folder's machine, "" for this one.
        fn machine(&self) -> String;
        fn path(&self) -> String;
    }

    extern "Rust" {
        // Open Folder's session for `dir`: running, else its saved one started, else a new one
        // started with the `wolf` binary. Blocks on a start; callable off the main thread.
        fn wolf_ffi_session_open(wolf: String, dir: String) -> FfiSessionTarget;
        // Starts session `session` in `dir` with `wolf` when no server runs it; never fresh.
        // Blocks on a start; callable off the main thread.
        fn wolf_ffi_session_ensure(wolf: String, session: String, dir: String) -> FfiSessionTarget;
        // Whether a server answers on session `session`'s socket.
        fn wolf_ffi_session_running(session: String) -> bool;
        // Ends session `session` on `machine`, "" for this one, and starts it again with `wolf`,
        // "" for none; refused as End Session unless `force`. Blocks; call it off the main thread.
        fn wolf_ffi_session_restart(
            wolf: String,
            machine: String,
            session: String,
            force: bool,
        ) -> FfiEndReply;
        // Session `session`: running, else saved; None for neither or an ID that does not parse.
        // Identifies its server, so call it off the main thread when it may be wedged.
        fn wolf_ffi_find_session(session: String) -> Option<FfiSessionListing>;
        // The running sessions, then the saved ones; identifies each server, so call it off the
        // main thread.
        fn wolf_ffi_list_sessions() -> Vec<FfiSessionListing>;
    }

    extern "Rust" {
        type FfiSessionTarget;

        // The session, "" when it could not be opened or started.
        fn session(&self) -> String;
        // Whether it is new, so it restored nothing and the tab is to be seeded.
        fn fresh(&self) -> bool;
        // Why it could not be opened or started; "" on success.
        fn error(&self) -> String;
    }

    extern "Rust" {
        type FfiSessionListing;

        fn id(&self) -> String;
        fn dir(&self) -> String;
        // Whether a server runs it; false for a saved session.
        fn running(&self) -> bool;
    }

    extern "Rust" {
        type FfiEndReply;

        // Whether the session ended; every other field is false or empty then.
        fn ended(&self) -> bool;
        // Whether an unsaved buffer refused the end.
        fn unsaved(&self) -> bool;
        // Whether a Neovim waiting on the user refused it.
        fn waiting(&self) -> bool;
        // The running programs that refused it.
        fn programs(&self) -> Vec<String>;
        // Why no answer came; "" when the server answered.
        fn error(&self) -> String;
    }

    extern "Rust" {
        type FfiSessionEnder;

        // As the handle's `end_session`, from any thread.
        fn end_session(&self, force: bool) -> FfiEndReply;
    }

    extern "Rust" {
        type WolfCoreHandle;

        // This core's wake-routing token, minted per handle and passed to every wake
        // callback so one process-global callback routes each wake to the right core.
        fn wake_token(&self) -> u64;
        fn read_frame(&self) -> FfiFrame;
        // A pane's grid with every cell resolved and copied; an absent grid yields a `0x0` frame.
        fn read_frame_for_grid(&self, grid: u64) -> FfiFrame;
        // Grid `grid`'s size without packing it; 0x0 for an absent grid or a gone core.
        fn grid_size(&self, grid: u64) -> FfiGridSize;
        // The editor's default colours; unset until nvim reports them, and for a gone core.
        fn default_fg(&self) -> FfiColor;
        fn default_bg(&self) -> FfiColor;
        // The grid the cursor is on; 0 for a gone core.
        fn cursor_grid(&self) -> u64;
        // The viewport of the window drawing into `grid`; all 0 when none does or the core is gone.
        fn grid_viewport(&self, grid: u64) -> FfiViewport;
        // Window `win`'s document in screen rows; all 0 when no count holds it or the core is gone.
        fn scroll_rows_for_win(&self, win: i64) -> FfiScrollRows;
        // Grid `grid`'s published frame, shared rather than copied; the empty frame (stamp 0, 0x0) for
        // an absent grid or a gone core.
        fn grid_frame(&self, grid: u64) -> FfiGridFrame;
        // Advanced by every change to the snapshot, a flush and each out-of-band facet alike; 0 for
        // a gone core.
        fn snapshot_generation(&self) -> u64;
        fn send_key(&self, ev: FfiKeyEvent);
        // Forwards via `nvim_input_mouse` on `ev.grid` with grid-local row/col; a no-op on an
        // unrecognized button/action discriminant.
        fn send_mouse(&self, ev: FfiMouseEvent);
        // Forwards via `nvim_input_mouse("wheel", …)`; a no-op on an unrecognized direction
        // discriminant.
        fn send_scroll(&self, ev: FfiScrollEvent);
        // Makes screen row `row` of window `win`'s document its first visible row, as a scrollbar
        // asks; an invalid or floating window does nothing.
        fn scroll_to_row(&self, win: i64, row: u64);
        fn resize(&self, cols: u16, rows: u16);
        // Resizes a single window `grid` (in cells); nvim echoes the authoritative
        // size back via `grid_resize`.
        fn resize_grid(&self, grid: u64, cols: u16, rows: u16);
        // Drains and returns all pending layout intents (splits + focus moves) in arrival order;
        // a caller that reads `pane_layout` never calls it. `FfiLayoutIntent` is opaque.
        fn drain_intents(&self) -> Vec<FfiLayoutIntent>;
        // Whether a layout intent waits for `drain_intents`; false for a gone core.
        fn has_pending_intents(&self) -> bool;
        // Drains and returns all pending user-triggered commands in arrival order.
        // `FfiCommand` is opaque so a `Vec` is supported.
        fn drain_commands(&self) -> Vec<FfiCommand>;
        // All windows nvim currently reports (the Swift side filters live editor
        // windows). `FfiWinInfo` is opaque so a `Vec` is supported.
        fn windows(&self) -> Vec<FfiWinInfo>;
        // The grid id bound to window handle `win`, or 0 if no window maps to it.
        fn grid_for_win(&self, win: i64) -> u64;
        // The currently active Neovim window handle, or 0 if not yet known.
        fn active_win(&self) -> i64;
        // Renders `tab` (pass `FfiAppTab::restored`'s output) via `tab_rebuild_spec` and realizes
        // it in the current tabpage's lone window; returns window handles in leaf order.
        fn rebuild_tab(&self, tab: &FfiAppTab) -> Vec<i64>;
        // Focuses a specific Neovim window (click-to-focus / resolved FocusDir).
        fn focus_win(&self, win: i64);
        // Hands `item`'s wait to this core, queued behind the file's placement; a wait it cannot
        // take ends with 1.
        fn wait_on(&self, item: &FfiOpenItem);
        // Advances core's pane model from what Neovim reported and publishes the layout; whether
        // the layout changed. Called on each wake; false for a gone core.
        fn sync_panes(&self) -> bool;
        // The pane layout last published; version 0 and no pane for a gone core.
        fn pane_layout(&self) -> FfiPaneLayout;
        // Splits the active pane along an `orientation` discriminant; an unknown one does nothing.
        fn pane_split(&self, orientation: u8);
        // Closes the active pane, as Neovim decides.
        fn pane_close(&self);
        // Zooms the active pane, or unzooms.
        fn pane_toggle_zoom(&self);
        // Opens, focuses or hides the drawer.
        fn pane_toggle_drawer(&self);
        // Moves divider `boundary` of the split at child-index `path` so its left or top child
        // takes `fraction` of the pair.
        fn pane_resize(&self, path: Vec<u32>, boundary: u32, fraction: f64);
        // Sets the drawer's share of the pane area's height.
        fn pane_resize_drawer(&self, share: f64);
        // Makes pane `pane` active at once and moves Neovim to its window.
        fn pane_focus(&self, pane: u64);
        // Sets the active pane's theme to Preview Theme command `command_kind`'s, and the default;
        // nothing for another command or a pane that shows no page.
        fn apply_preview_theme_command(&self, command_kind: u8);
        // Sets pane `pane`'s theme to the one `theme` names, a `theme_names` name, and the
        // default; nothing for another name or a pane that shows no page.
        fn pane_set_theme(&self, pane: u64, theme: String);
        // The pane area's size in cells, which a resize keeps the smallest pane in.
        fn pane_set_area(&self, cols: u16, rows: u16);
        // Moves tree pane `pane` to edge `edge`, a `pane_edge` discriminant, of tree pane `target`;
        // an unknown edge does nothing.
        fn pane_move(&self, pane: u64, target: u64, edge: u8);
        // Whether a drag of pane `pane` may start, by `wolf_core::may_drag_pane`; false for a gone
        // core.
        fn pane_may_drag(&self, pane: u64) -> bool;
        // The drop target of a drag of `dragged` with the pointer at `(x, y)` over `panes`, which
        // `rects` gives four values each: x, y, width, height. Not found for a gone core.
        fn pane_drop_target(
            &self,
            panes: Vec<u64>,
            rects: Vec<f64>,
            dragged: u64,
            x: f64,
            y: f64,
        ) -> FfiDropTarget;
        // Opens `path` in the pane core's pane model chooses, at 1-based `line` and `col` when
        // `line` is not 0.
        fn place_file(&self, path: String, line: u64, col: u64);
        // As `place_file`, handing the tab `item`'s wait once the file is placed; a gone core ends
        // the wait with 1.
        fn place_file_waiting(&self, path: String, line: u64, col: u64, item: &FfiOpenItem);
        // The window Preview or Edit in Another Pane binds into: 0 to split, none from the drawer,
        // with no pane or for a gone core.
        fn other_pane_window(&self, prefer_right: bool) -> Option<i64>;
        // Restores saved tab `tab`, as saved, into core's pane model once its first pane binds.
        fn restore_panes(&self, tab: &FfiAppTab);
        // Takes `tab`, as saved, as the tab core writes until it captures its own.
        fn seed_tab(&self, tab: &FfiAppTab);
        // Whether the tab has a folder; without one core writes an empty tab. Set before the
        // tab's first wake.
        fn set_has_folder(&self, has_folder: bool);
        // The tab's sidebar, which core writes as handed. A `sidebar_mode` of UNSET or an unknown
        // one hands `visible` alone; TREE or SEARCH hands every field, an empty query included.
        fn set_sidebar(
            &self,
            visible: bool,
            mode: u8,
            query: String,
            case_sensitive: bool,
            use_regex: bool,
            all_files: bool,
        );
        // The scroll preview window `win` reports, the fraction of its page above the viewport;
        // none while a restored scroll waits to apply. A value that is not finite is ignored.
        fn set_preview_scroll(&self, win: i64, scroll: f64);
        // Captures every pane's view, then saves the tab: at a tab switched away from, a window
        // closing and quit. Blocks briefly on each edit pane's cursor.
        fn capture_views(&self);
        // Whether core has a saved tab for this tab; false for a gone core.
        fn has_saved_tab(&self) -> bool;
        // The tab core last saved; an empty tab when there is none.
        fn saved_tab(&self) -> FfiAppTab;
        // `mod liveness`, a lock-free read with no RPC, polled on each wake to drive the crash/stall
        // overlay. DEAD when the core is gone.
        fn liveness(&self) -> u8;
        // Force-kills and respawns the captive nvim in place, re-running setup, and reopens its
        // open files; false when the core is gone or the respawn failed.
        fn restart(&self) -> bool;
        // `WolfCore::may_auto_restart`: whether core restarts the dead nvim by itself, one answer
        // per death; false when the core is gone or its nvim is not dead.
        fn may_auto_restart(&self) -> bool;
        // `nvim_ui_set_focus`: true when the core's tab gains focus (FocusGained -> WolfAutoRead
        // `:checktime`), false when it loses it. nvim fires the autocmd on every call.
        fn set_ui_focus(&self, gained: bool);
        fn shutdown(&self);
        // Like `shutdown`, but kills Neovim rather than asking it to quit, so the swap files of its
        // unsaved buffers survive: for a close the tab's Neovim did not check.
        fn kill(&self);
        // Whether the handle is attached to a session server, so `shutdown`, `kill` and a caught
        // panic detach it and leave the session running.
        fn detaches(&self) -> bool;
        // The attached session's ID, "" for a handle that is not attached.
        fn session_id(&self) -> String;
        // The machine of the attached session, "" for this one.
        fn machine(&self) -> String;
        // The attached session's directory, as its server answered; "" when not attached.
        fn session_dir(&self) -> String;
        // Whether the session ended, here or in another client: the tab closes unasked.
        fn session_ended(&self) -> bool;
        // Whether the connection to the session's server was lost without the session ending.
        fn connection_lost(&self) -> bool;
        // Whether the client drives the session; true but for a client another took it from.
        fn is_driver(&self) -> bool;
        // Makes the client the session's driver once the server takes it.
        fn take_driver(&self);
        // Ends the session, refusing an unsaved buffer, a waiting Neovim or a running program
        // unless `force`. The default, not ended, for a handle that is not on a server.
        fn end_session(&self, force: bool) -> FfiEndReply;
        // An ender of the attached session, which may be used on any thread; one that answers
        // the default for a handle that is not on a server.
        fn session_ender(&self) -> FfiSessionEnder;
        // A streaming file search over the core's cwd, fed by the file-search wake. Infallible:
        // empty-backed when the core is gone.
        fn start_file_search(&self) -> FfiFileSearch;
        // A separate long-lived file search for the file-tree sidebar, fed by the tree wake.
        // Same empty-backed fallback as `start_file_search`.
        fn start_tree_search(&self) -> FfiFileSearch;
        // A ripgrep-backed content search fed by the search wake; the bools are the panel's toggles.
        // Empty-backed when the core is gone or `WOLF_RG_BIN` is unset.
        fn start_search(
            &self,
            query: String,
            use_regex: bool,
            case_sensitive: bool,
            all_files: bool,
        ) -> FfiSearch;
        // nvim's `ignorecase`, read once to seed the panel's case-sensitive toggle as its inverse.
        // Blocks briefly; false on error, timeout or shutdown.
        fn ignorecase(&self) -> bool;
        // Opens `path` at `line` (1-based) and `col` (0-based byte offset) via `InputEvent::OpenAt`;
        // the input pump records the MRU. A no-op when the core is gone.
        fn open_at(&self, path: String, line: u64, col: u64);
        // A fresh palette session over every machine's recent folders and the command MRU; the front-end
        // adds each other window via `add_window`, then calls `ranked`. Empty-backed once the core is gone.
        fn command_palette(&self) -> FfiCommandPalette;
        // The absolute path of the buffer currently being edited (canonicalized
        // by core), or the empty string for an unnamed buffer / shut-down core.
        fn current_file(&self) -> String;
        // nvim's live, canonicalized cwd (tracks `:cd`/`DirChanged`); empty until nvim first reports
        // it, and after shutdown.
        fn cwd(&self) -> String;
        // `WolfCore::recent_dirs` as strings; empty once the core is gone.
        fn recent_dirs(&self) -> Vec<String>;
        // `WolfCore::record_recent_dir`, Open Folder's record of the folder it opened. A no-op once
        // the core is gone.
        fn record_recent_dir(&self, path: String);
        // The `WolfTitlebar` group's background, which macOS prefers to `Normal`'s for the titlebar;
        // unset when the group is absent or cleared, or the core is gone.
        fn theme_titlebar_bg(&self) -> FfiColor;
        // The `WolfTitlebar` group's foreground, carried and applied by no front-end. Same unset
        // convention as `theme_titlebar_bg`.
        fn theme_titlebar_fg(&self) -> FfiColor;
        // The statusbar strings for the window drawing into `grid`. An unnamed buffer, a grid with no
        // window or a shut-down core yields `[No Name]` with an empty display path.
        fn pane_status_for_grid(&self, grid: u64) -> FfiPaneStatus;
        // What window `win` shows, keyed by the window handle it is given. Not reported for an
        // unknown window or a shut-down core.
        fn win_buffer(&self, win: i64) -> FfiWinBuffer;
        // Window `win`'s cursor and top line, read from the snapshot for the state capture. Never
        // blocks; not found for `win <= 0`, a window the snapshot lacks, or a shut-down core.
        fn window_cursor(&self, win: i64) -> FfiWindowCursor;
        // Close Tab's check in the tab's Neovim, as `mod close_tab_answer`: WAITING at once while
        // Neovim waits on the user, else it blocks up to the RPC timeout; NO_ANSWER on a failure.
        fn request_close_tab(&self) -> u8;
        // Close Window's and Quit's silent ask of the tab's Neovim, as `mod unsaved_answer`. It
        // answers WAITING and blocks as `request_close_tab` does.
        fn request_unsaved(&self) -> u8;
        // Echoes E37 or E162 for the tab's first modified buffer: true when it echoed, false
        // when nothing is unsaved, on an error or for a shut-down core. Blocks like the ask.
        fn show_unsaved(&self) -> bool;
        // Opens `path` (an absolute filesystem path) in Neovim via
        // `InputEvent::Open`; the core's input pump records the MRU.
        fn open(&self, path: String);
        // `WolfCore::echo_error`: `message` shows in the message toast as an error and stays in
        // `:messages`. A no-op when the core is gone.
        fn echo_error(&self, message: String);
        // Changes the tab's cwd to absolute `path` via `InputEvent::Chdir`, which is `:tcd`.
        fn chdir(&self, path: String);
        // `:set background=dark|light` via `InputEvent::SetBackground`. The macOS front-end pushes
        // the resolved appearance at launch and live in `auto` mode. A no-op when the core is gone.
        fn set_background(&self, dark: bool);
        // Close Pane via `InputEvent::ClosePane`: closes the current split, or on the tab's last
        // pane closes the tab as `:q` does there.
        fn close_pane(&self);
        // Splits the active pane, stacked (`:split`) or side by side (`:vsplit`), through
        // `WolfCore::split_pane`; Neovim's current window decides the new pane's kind.
        fn split_horizontal(&self);
        fn split_vertical(&self);
        // Opens an empty buffer named the next free `Untitled N.md` (markdown-typed, never written)
        // via `InputEvent::NewBuffer` (the `wolf_new_untitled` Lua helper).
        fn new_buffer(&self);
        // Toggles the terminal drawer through `WolfCore::toggle_terminal`, which
        // starts the drawer's session when none is live.
        fn toggle_terminal(&self);
        // Toggles content width between the `PaneContainerView.maxGridCols` cap and full pane width
        // via the `wolf_toggle_full_width` Lua helper, which targets a preview scratch's source buffer.
        fn toggle_full_width(&self);
        // Whether the active buffer (a preview scratch's source) has a truthy `b:wolf_full_width`.
        // Drives the View > Use full width for content checkmark; false when the core is gone.
        fn is_full_width_active(&self) -> bool;
        // Edit in Place through `WolfCore::edit_in_place`: whether it changed a pane; false when
        // the core is gone.
        fn edit_in_place(&self) -> bool;
        // The per-window full-width flag the front-end threads into a pane's geometry (`maxCols: nil`
        // vs `PaneContainerView.maxGridCols`). False when the core is gone or `win` is not in the map.
        fn full_width_for_win(&self, win: i64) -> bool;
        // The visual selection yanked to text (blocks briefly); empty outside visual mode, for an empty
        // selection, or when the core is gone. The front-end writes the pasteboard only when non-empty.
        fn copy_selection(&self) -> String;
        // Pastes `text` into the active document via `InputEvent::Paste`
        // (`nvim_paste`). A no-op when the core is gone.
        fn paste(&self, text: String);
        // A fresh buffer-picker session seeded from a blocking snapshot of the listed buffers plus
        // the live cwd; the front-end filters via `ranked`. Empty-backed when the core is gone.
        fn buffer_picker(&self) -> FfiBufferPicker;
        // Switches the live active window to `bufnr` (`nvim_win_set_buf` + per-pane view restore).
        // A no-op when the core is gone or no active window is known.
        fn switch_buffer(&self, bufnr: i64);
        // Whether the active document is in Neovim visual mode (`v`/`V`/`<C-v>`).
        // Gates the Edit > Copy menu item. False when the core is gone.
        fn is_visual_mode(&self) -> bool;
        // Whether the active buffer's filetype is `markdown`; gates View > Preview and its palette
        // row. False when the core is gone.
        fn is_markdown_active(&self) -> bool;
        // Whether the active buffer is a preview (carries `b:wolf_preview_source`); gates View >
        // Edit. False when the core is gone.
        fn is_preview_active(&self) -> bool;
        // Edit: binds a preview pane's source in its place, or makes a pane that edits in place
        // plain, and returns the bufnr it shows; 0 from another pane, on error, or with no core.
        fn edit_source(&self) -> i64;
        // Replaces the active pane's Markdown buffer with its preview in place and returns the
        // scratch bufnr. Blocks briefly; 0 off Markdown, on error, or when the core is gone.
        fn open_preview(&self) -> i64;
        // The body core last pushed for Markdown buffer `source_bufnr` whole, its HTML and page
        // from one snapshot read; empty before a push or when the core is gone.
        fn pushed_body(&self, source_bufnr: i64) -> FfiPushedBody;
        // The colour custom properties of a preview page's root style, from core's resolved
        // preview colours; `""` until Neovim reports them.
        fn preview_colour_properties(&self) -> String;
        // The image `uri` (a `wolf-preview:` URI) preview window `win` asked for, under core's
        // guard. Reads the file; not found on a refusal or when the core is gone.
        fn preview_asset(&self, win: i64, uri: String) -> FfiPreviewAsset;
        // Repoints preview window `win` at the Markdown file at absolute `path` (a clicked link) and
        // returns its source bufnr. Blocks briefly; 0 on failure, and the front-end falls back.
        fn preview_file(&self, win: i64, path: String) -> i64;
        // Previews open buffer `bufnr` in window `win` (0 = current); returns the source bufnr.
        // Blocks briefly; 0 if invalid, unnamed or not Markdown, and the front-end uses switch_buffer.
        fn preview_buffer(&self, win: i64, bufnr: i64) -> i64;
        // Previews the active Markdown file in `target_win` if usable, else splits right (a vertical
        // Split intent); focus stays put. Blocks briefly; returns the source bufnr, 0 on failure.
        fn preview_in_other(&self, target_win: i64) -> i64;
        // Edits a preview's source or an in-place pane's buffer in `target_win` if usable, else
        // splits (editor left), and focuses that pane. Blocks briefly; the bound bufnr, or 0.
        fn edit_in_other(&self, target_win: i64) -> i64;
        // Gives the core the tab ID `saved` names, else a fresh one, for its saved tab, and an
        // unattached core its tab's session for its terminals; returns it lowercase, "" once gone.
        fn assign_tab_id(&self, saved: String) -> String;
        // The session ID the core's terminals carry in WOLF_SESSION_ID, lowercase; "" for none.
        fn terminal_session_id(&self) -> String;
        // One `FfiPreview` per window showing a preview scratch, joined to its source's live
        // changedtick and pushed body. Empty when the core is gone.
        fn previews(&self) -> Vec<FfiPreview>;
        // One `FfiInPlace` per window of an edit pane that edits in place while it shows a named
        // Markdown buffer, joined to its pushed body. Empty when the core is gone.
        fn in_place(&self) -> Vec<FfiInPlace>;
        // Window `win`'s frame, the body it names and its presentation with `focused` its pane's
        // focus, from one snapshot read; empty while it has no frame or when the core is gone.
        fn in_place_frame(&self, win: i64, focused: bool) -> FfiInPlaceFrame;
        // Hands core `view`, what window `win`'s edit-in-place or preview page answered to
        // `view()`, unread; a no-op when the core is gone.
        fn page_view(&self, win: i64, view: String);
        // The presentation of preview window `win`'s pager, for its page's `__wolfPager.present`;
        // "" while it has none or when the core is gone.
        fn preview_pager(&self, win: i64) -> String;
        // The match string of preview window `win`, for its page's `__wolfPager.paint`; "" while
        // core answers none or when the core is gone.
        fn preview_paint(&self, win: i64) -> String;
        // Core's question to preview window `win`'s page about its raw-markup blocks, for its
        // page's `__wolfInPlace.read`; "" while it shows no body or when the core is gone.
        fn raw_question(&self, win: i64) -> String;
        // Hands core `answer`, what window `win`'s page answered to `read()`, unread; a no-op
        // when the core is gone.
        fn raw_text(&self, win: i64, answer: String);
        // Hands core `hit`, what window `win`'s edit-in-place page answered to `hit()` at the
        // pointer, unread with `ev`; a no-op on an unknown discriminant or a gone core.
        fn page_mouse(&self, win: i64, hit: String, ev: FfiPageMouse);
        // Whether pane `win` can go Back in its navigation history; a snapshot read with no RPC.
        // False for an unknown window, a never-navigated pane, the terminal drawer, or a gone core.
        fn history_can_back(&self, win: i64) -> bool;
        // Whether pane `win` has a newer entry to go Forward to. Same contract.
        fn history_can_forward(&self, win: i64) -> bool;
        // Queues a move of pane `win` one entry back, made at its turn and reverted if it fails; a
        // no-op at the bottom of the stack, for an unknown window, or for a gone core.
        fn history_back(&self, win: i64);
        // Queues a move of pane `win` one entry FORWARD. Same contract as `history_back`.
        fn history_forward(&self, win: i64);
        // Queues a move of pane `win` to stack `index` (an `FfiHistoryEntry::index`); a no-op for
        // the cursor's own index, so clicking the checkmarked row does nothing.
        fn history_jump(&self, win: i64, index: u32);
        // Pane `win`'s History-menu rows, newest first, capped at 10 distinct targets, with final
        // labels and at most one `is_current`. Empty when the core is gone.
        fn history_entries(&self, win: i64) -> Vec<FfiHistoryEntry>;
        // The native command line (`ext_cmdline`); inactive when none is showing or the core is gone.
        fn cmdline(&self) -> FfiCmdline;
        // The completion popup (`ext_popupmenu`) as an opaque `FfiPum`
        // (visible / selected / anchor + items). Hidden when the core is gone.
        fn pum(&self) -> FfiPum;
        // The message toast (`ext_messages`); its colors are resolved in Rust over `NormalFloat`'s.
        // Hidden when the core is gone.
        fn toast(&self) -> FfiToast;
        // Starts a session in `win` (0 = current) per `mod terminal_target`; "" runs the user's
        // shell, else `/bin/sh -c command`. Blocks briefly; 0 on failure or a gone core.
        fn open_terminal(&self, win: i64, target: u8, command: String) -> u64;
        // Shows live session `id` in `win` per `mod terminal_target`; false for an unknown id,
        // an unknown target or a gone core. Blocks briefly.
        fn bind_terminal(&self, id: u64, win: i64, target: u8) -> bool;
        // `bind_terminal` queued behind earlier input; false for an id with no running
        // session, an unknown target or a gone core. Never blocks.
        fn queue_bind_terminal(&self, id: u64, win: i64, target: u8) -> bool;
        // The directory session `id`'s shell is in; "" when unknown or the core is gone.
        fn terminal_cwd(&self, id: u64) -> String;
        // Session `id`'s latest frame; the empty frame (version 0, 0x0) for an unknown id or a
        // gone core.
        fn terminal_frame(&self, id: u64) -> FfiTerminalFrame;
        // A key through core's `<C-w>` router to session `id`; an unknown kind is dropped.
        fn terminal_key(&self, id: u64, ev: FfiKeyEvent);
        // Text as typed, such as an input method's commit.
        fn terminal_text(&self, id: u64, text: String);
        // A paste, bracketed when the program set mode 2004.
        fn terminal_paste(&self, id: u64, text: String);
        // `kind` per `mod terminal_mouse_kind`, `button` per `mod mouse_button` (NONE included),
        // `mods` per `mod terminal_mods`; x and y in the cell pixels of the last resize.
        fn terminal_mouse(&self, id: u64, kind: u8, button: u8, x: f64, y: f64, mods: u8);
        // A wheel scroll of `lines`; `direction` per `mod scroll_dir`, the rest as terminal_mouse.
        fn terminal_scroll(&self, id: u64, direction: u8, lines: u16, x: f64, y: f64, mods: u8);
        // Makes row `offset` of session `id`'s scrollback, as its frame's scrollbar counts rows,
        // the first it shows, as a scrollbar asks; an offset past the bottom shows the bottom.
        fn terminal_scroll_to(&self, id: u64, offset: u64);
        // Pane focus or window activation, reported to a program that set mode 1004.
        fn terminal_focus(&self, id: u64, gained: bool);
        // Marks session `id` shown while a pane on screen displays it; a hidden one publishes no
        // frame and fires no wake. A no-op for an unknown id or a gone core.
        fn set_terminal_shown(&self, id: u64, shown: bool);
        // Sizes session `id` and its pty from the pane's content area, in cells and pixels.
        fn resize_terminal(&self, id: u64, cols: u16, rows: u16, cell_w_px: u32, cell_h_px: u32);
        // Kill Terminal's call: hangs terminal `id` up, shown or hidden.
        fn close_terminal(&self, id: u64);
        // The running sessions, ascending; empty when the core is gone.
        fn live_terminals(&self) -> Vec<u64>;
        // Show Terminal's call: `queue_bind_terminal` into the active pane, the drawer included,
        // moving it from any other window; false for an id with no running terminal or a gone core.
        fn show_terminal(&self, id: u64) -> bool;
        // Rename Terminal's call: the trimmed name, or the default name when that is empty;
        // false for an id with no running terminal or a gone core.
        fn rename_terminal(&self, id: u64, name: String) -> bool;
        // New Terminal's call: opens a terminal in Neovim's current window, the drawer included,
        // as `:terminal` does there; a no-op when the core is gone.
        fn new_terminal(&self);
        // Each running terminal, ascending, for the terminal picker; empty when the core is gone.
        fn terminal_list(&self) -> Vec<FfiTerminalInfo>;
        // The text of session `id`'s selection; "" when nothing is selected.
        fn terminal_selection_text(&self, id: u64) -> String;
    }

    extern "Rust" {
        type FfiTerminalFrame;

        // Monotonic per session; 0 for the empty frame.
        fn version(&self) -> u64;
        fn cols(&self) -> u16;
        fn rows(&self) -> u16;
        // The frame version at which `row` last changed; 0 out of range.
        fn row_version(&self, row: u16) -> u64;
        // Row `row`'s cells, left to right; empty out of range.
        fn row_cells(&self, row: u16) -> Vec<FfiTerminalCell>;
        // Whether `row` has selected columns, from `row_selection_start` to `_end` inclusive.
        fn row_has_selection(&self, row: u16) -> bool;
        fn row_selection_start(&self, row: u16) -> u16;
        fn row_selection_end(&self, row: u16) -> u16;
        // False while the cursor is scrolled out of view; the cursor accessors then read 0.
        fn has_cursor(&self) -> bool;
        fn cursor_col(&self) -> u16;
        fn cursor_row(&self) -> u16;
        fn cursor_visible(&self) -> bool;
        fn cursor_blinking(&self) -> bool;
        // `mod terminal_cursor_style`.
        fn cursor_style(&self) -> u8;
        fn default_fg(&self) -> FfiColor;
        fn default_bg(&self) -> FfiColor;
        // Unset when the editor sets no cursor colour.
        fn cursor_color(&self) -> FfiColor;
        fn scrollbar_total(&self) -> u64;
        fn scrollbar_offset(&self) -> u64;
        fn scrollbar_len(&self) -> u64;
        // Whether the program tracks the mouse.
        fn mouse_tracking(&self) -> bool;
        fn title(&self) -> String;
        // The directory the shell last reported; "" for none.
        fn pwd(&self) -> String;
        // The basename of the session's program.
        fn shell(&self) -> String;
        fn has_exited(&self) -> bool;
        // The exit code, or 128 plus the signal; 0 while running.
        fn exit_code(&self) -> i32;
    }

    extern "Rust" {
        type FfiTerminalInfo;

        fn id(&self) -> u64;
        // The basename of the terminal's program.
        fn program(&self) -> String;
        // The terminal's name, the one a person gave it else its default.
        fn name(&self) -> String;
        // The directory its shell is in; "" when unknown.
        fn cwd(&self) -> String;
        // Whether a program other than the shell holds the pty's foreground.
        fn running(&self) -> bool;
        // The window showing it; 0 while it is hidden.
        fn win(&self) -> i64;
        // Whether that window is the drawer.
        fn in_drawer(&self) -> bool;
    }

    extern "Rust" {
        type FfiTerminalCell;

        // The grapheme cluster; "" for an empty cell or a spacer.
        fn text(&self) -> String;
        // Unset for the frame's default; never swapped for inverse.
        fn fg(&self) -> FfiColor;
        fn bg(&self) -> FfiColor;
        // `mod terminal_flag` bits.
        fn flags(&self) -> u8;
        // `mod terminal_underline`.
        fn underline(&self) -> u8;
        // `mod terminal_cell_width`.
        fn width(&self) -> u8;
    }

    extern "Rust" {
        type FfiPreview;

        // The preview WINDOW handle (the pane showing the web view).
        fn win(&self) -> i64;
        // The SOURCE Markdown buffer's number (passed to `pushed_body`).
        fn source_bufnr(&self) -> i64;
        // The source file's BASENAME (e.g. "alpha.md"), for the pane statusbar.
        fn source_name(&self) -> String;
        // The source file's absolute path.
        fn source_path(&self) -> String;
        // The source\'s cwd/home-relative display path (e.g. "crates/wolf-macos/README.md"), for
        // the preview pane's secondary statusbar line.
        fn source_display_path(&self) -> String;
        // The source buffer's current `changedtick` (0 until the first `wolf_markdown_dirty`).
        fn source_tick(&self) -> u64;
        // The version of the body core last pushed for the source, which the front-end reloads
        // on; 0 until a body is pushed.
        fn body_version(&self) -> u64;
        // The base URI the page loads against, `wolf-preview://` and the source path; "" for none.
        fn base_uri(&self) -> String;
        // Whether the source buffer has `b:wolf_full_width`; the web view then fills the inset pane
        // instead of the centered rect capped at `PaneContainerView.maxGridCols`.
        fn source_full_width(&self) -> bool;
        // The followed editor cursor's line, 1-based to match the `wl-{L}-{C}` markers. 0 while no
        // editor pane shows the source or before it reports, meaning "unknown": do not scroll.
        fn source_cursor_line(&self) -> u32;
        // The followed editor cursor's COLUMN, a 0-based CHARACTER column, NOT a byte column. 0
        // whenever the line is.
        fn source_cursor_col(&self) -> u32;
        // Whether the pane's current history entry recorded a scroll for this preview, which the
        // front-end restores when the pane arrives at the preview.
        fn has_history_scroll(&self) -> bool;
        // That scroll, the fraction of the page above the viewport; 0 when there is none.
        fn history_scroll(&self) -> f64;
    }

    extern "Rust" {
        type FfiInPlace;

        // The WINDOW handle of the edit pane whose page this is.
        fn win(&self) -> i64;
        // The Markdown buffer's number (passed to `pushed_body`).
        fn source_bufnr(&self) -> i64;
        // The buffer's file's absolute path.
        fn source_path(&self) -> String;
        // The version of the body core last pushed for the buffer; 0 until a body is pushed.
        fn body_version(&self) -> u64;
        // The base URI the page loads against, `wolf-preview://` and the path; "" for none.
        fn base_uri(&self) -> String;
        // Whether the buffer has `b:wolf_full_width`, as `FfiPreview.source_full_width`.
        fn source_full_width(&self) -> bool;
        // The window's own cursor line, 1-based to match the `wl-{L}-{C}` markers; 0 until reported.
        fn cursor_line(&self) -> u32;
        // The window's own cursor COLUMN, a 0-based CHARACTER column; 0 whenever the line is.
        fn cursor_col(&self) -> u32;
    }

    extern "Rust" {
        type FfiPushedBody;

        // The body's HTML; "" for none.
        fn html(&self) -> String;
        // The whole page around the body in theme `theme`, a `pane_themes` name (any other reads
        // as Traditional), with `root_style` on its `<html>` tag; "" for none.
        fn page(&self, theme: String, root_style: String) -> String;
        // The patch from `older`'s body to this one, the JSON a page applies; "" for none.
        fn patch(&self, older: &FfiPushedBody) -> String;
    }

    extern "Rust" {
        type FfiInPlaceFrame;

        // The version of the body the frame names; 0 for no frame.
        fn body_version(&self) -> u64;
        // The frame's presentation, the JSON `present()` takes; "" while there is no frame or grid.
        fn presentation(&self) -> String;
        // The string `paint()` takes for the frame's page; "" while core has none.
        fn paint(&self) -> String;
        // Core's question to the frame's page about its raw-markup blocks; "" for none.
        fn question(&self) -> String;
        // The HTML of the body the frame names; "" for none.
        fn html(&self) -> String;
        // The body the frame names, which a front-end keeps for the page it swaps it into.
        fn body(&self) -> FfiPushedBody;
        // The patch from `older`'s body to the one the frame names; "" for none.
        fn patch(&self, older: &FfiPushedBody) -> String;
    }

    extern "Rust" {
        type FfiPreviewAsset;

        // Whether core served the image.
        fn found(&self) -> bool;
        // Its MIME type; "" when not found.
        fn mime(&self) -> String;
        // Its bytes; empty when not found.
        fn bytes(&self) -> Vec<u8>;
    }

    extern "Rust" {
        type FfiPreviewLink;

        // A `preview_link_kind` discriminant.
        fn kind(&self) -> u8;
        // The URI to launch, for `OPEN_EXTERNALLY`; "" otherwise.
        fn uri(&self) -> String;
        // The decoded fragment; "" when `has_fragment` is false.
        fn fragment(&self) -> String;
        // Whether the link carried a fragment.
        fn has_fragment(&self) -> bool;
        // The decoded path to preview, for `PREVIEW_FILE`; "" otherwise.
        fn path(&self) -> String;
        // Why the link is not followed, a mid-sentence clause, for `REFUSE`; "" otherwise.
        fn reason(&self) -> String;
    }

    extern "Rust" {
        type FfiCellShapes;

        // Whether core draws the character; false leaves it to the font, with every column empty.
        fn drawn(&self) -> bool;
        // The filled rects, `x0, y0, x1, y1` each.
        fn rects(&self) -> Vec<f64>;
        // The stroked lines, `x0, y0, x1, y1, width` each.
        fn lines(&self) -> Vec<f64>;
        // The stroked arcs, each `from, control1, control2, to` as x and y each, then `width`.
        fn arcs(&self) -> Vec<f64>;
        // Every polygon's vertices as `x, y` pairs, one polygon after another; `polygon_ends`
        // gives the index past each polygon's last vertex, counted in vertices.
        fn polygon_points(&self) -> Vec<f64>;
        fn polygon_ends(&self) -> Vec<u32>;
        // The partial fills, `x0, y0, x1, y1, coverage` each.
        fn shades(&self) -> Vec<f64>;
    }

    extern "Rust" {
        type FfiHistoryEntry;

        // The disambiguated menu label, e.g. "bar/README.md", "Preview: alpha.md",
        // "Terminal 2", "Untitled". Already home-abbreviated; draw it verbatim.
        fn display(&self) -> String;
        // The STACK index to hand back to `history_jump`. For the checkmarked row
        // this is the CURSOR's own index, so clicking it is a true no-op.
        fn index(&self) -> u32;
        // Whether this row draws the checkmark (at most one row per menu; NONE when
        // the cursor's target fell outside the 10-distinct-row cap).
        fn is_current(&self) -> bool;
    }

    extern "Rust" {
        type FfiFileSearch;

        // The top `max` entries for `query` against the latest streamed snapshot; an empty `query`
        // lists all entries MRU-first.
        fn ranked(&self, query: String, max: usize) -> Vec<FfiFileEntry>;
        // The immediate children of `dir` ("" = the cwd root) from the latest snapshot, directories
        // first then files, each case-insensitive by name.
        fn children_of(&self, dir: String) -> Vec<FfiTreeNode>;
        // Maps an absolute path to its tree-display rel-path (EXACT entry-path
        // match), or the empty string when no streamed entry matches.
        fn rel_path_for(&self, abs: String) -> String;
        // The current file-search snapshot version (0 when no session backs this
        // handle). The sidebar reloads its outline only when this advances.
        fn version(&self) -> u64;
    }

    extern "Rust" {
        type FfiFileEntry;

        // The display string (path relative to the search root) shown + ranked.
        fn display(&self) -> String;
        // The absolute filesystem path, handed back to `WolfCoreHandle::open`.
        fn path(&self) -> String;
    }

    extern "Rust" {
        type FfiTreeNode;

        // The immediate component name (the last segment of `rel_path`).
        fn name(&self) -> String;
        // The full relative, `/`-separated path from the cwd root to this node.
        fn rel_path(&self) -> String;
        // The absolute filesystem path for a File node; the empty string for a
        // Dir node.
        fn abs_path(&self) -> String;
        // Whether this node is a directory (vs. a leaf file).
        fn is_dir(&self) -> bool;
    }

    extern "Rust" {
        // The ancestor dir rel-paths of `rel_path`, root down to its parent (`"src/main.rs"` ->
        // `["src"]`). A free fn delegating to `wolf_core::tree`.
        fn wolf_ffi_ancestors_to_reveal(rel_path: String) -> Vec<String>;
    }

    extern "Rust" {
        type FfiSearch;

        // The content-search snapshot version (0 when no session backs this handle); the panel
        // reloads its results only when it advances.
        fn version(&self) -> u64;
        // Core's capped projection of the latest snapshot, lines windowed to `budget` characters,
        // as columns, so one version crosses in a fixed number of calls whatever its row count.
        fn projection(&self, budget: u32) -> FfiSearchProjection;
    }

    extern "Rust" {
        type FfiSearchProjection;

        // Every string the rows draw, in row order: each file's label, then its absolute path,
        // then the display text of each of its line rows.
        fn text(&self) -> String;
        // Each string's end byte offset in `text`.
        fn text_ends(&self) -> Vec<u32>;
        // The line rows under each file row.
        fn file_line_counts(&self) -> Vec<u32>;
        // Per line row, in row order: the 1-based line number of the match.
        fn line_numbers(&self) -> Vec<u64>;
        // Per line row: the 0-based byte column of the first submatch, for `open_at`.
        fn line_columns(&self) -> Vec<u32>;
        // Per line row: whether context was hidden left of the window (leading ellipsis).
        fn truncated_left(&self) -> Vec<bool>;
        // Per line row: whether context was hidden right of the window (trailing ellipsis).
        fn truncated_right(&self) -> Vec<bool>;
        // Per line row: how many bold ranges it has in `range_starts` and `range_ends`.
        fn range_counts(&self) -> Vec<u32>;
        // The bold ranges flattened in row order, as byte offsets into that row's display text.
        fn range_starts(&self) -> Vec<u32>;
        fn range_ends(&self) -> Vec<u32>;
        // Core's notice for a panel that does not show every match, "" when it shows them all.
        fn notice(&self) -> String;
    }

    extern "Rust" {
        type FfiConfig;

        // The resolved font family name (e.g. "iA Writer Mono S").
        fn font_family(&self) -> String;
        // The resolved font size, in points.
        fn font_size(&self) -> f64;
        // The resolved line-height, as a percentage of the font size (130 == 130%).
        fn line_height(&self) -> f64;
        // The resolved appearance mode as a discriminant (see the `appearance`
        // module: AUTO=0, DARK=1, LIGHT=2). Swift maps it via `AppearanceMode`.
        fn appearance(&self) -> u8;
        // On macOS, whether the Option key acts as Alt (`<M-…>` mappings) rather
        // than composing accented characters. Defaults to false (option-as-option).
        fn macos_option_as_alt(&self) -> bool;
    }

    extern "Rust" {
        // Loads the resolved user config, reading or creating `wolf-config.yaml` in the platform
        // prefs dir. A free fn needing no live core; infallible (defaults on any error).
        fn wolf_ffi_load_config() -> FfiConfig;
    }

    extern "Rust" {
        // A free fn needing no live core: `wolf_core::FONT_LICENSE_NOTICES`, verbatim.
        fn wolf_ffi_font_license_notices() -> String;
    }

    extern "Rust" {
        // A free fn needing no live core: `wolf_core::LIBRARY_LICENSE_NOTICES`, verbatim.
        fn wolf_ffi_library_license_notices() -> String;
    }

    extern "Rust" {
        type FfiAppState;

        // The saved windows, frontmost first; empty when nothing was saved.
        fn windows(&self) -> Vec<FfiAppWindow>;
    }

    extern "Rust" {
        type FfiAppWindow;

        // The window's ID, lowercase.
        fn id(&self) -> String;
        // Whether the frame carries a position; false means x and y read 0.
        fn has_position(&self) -> bool;
        fn x(&self) -> f64;
        fn y(&self) -> f64;
        fn width(&self) -> f64;
        fn height(&self) -> f64;
        fn active_tab(&self) -> u32;
        fn minimized(&self) -> bool;
        fn tabs(&self) -> Vec<FfiAppTab>;
    }

    extern "Rust" {
        type FfiAppTab;

        // The tab's ID, lowercase; "" for a project state's tab, which has none.
        fn id(&self) -> String;
        // The tab's directory: "" for an empty tab, and the asked one for a project state's tab.
        fn directory(&self) -> String;
        fn has_root(&self) -> bool;
        // The root node, or an empty edit pane when `has_root` is false.
        fn root(&self) -> FfiAppNode;
        // A `pane_ref` discriminant, and the pane index that `PANE` reads.
        fn focused_kind(&self) -> u8;
        fn focused_index(&self) -> u32;
        fn zoomed_kind(&self) -> u8;
        fn zoomed_index(&self) -> u32;
        fn sidebar_visible(&self) -> bool;
        // A `sidebar_mode` discriminant.
        fn sidebar_mode(&self) -> u8;
        fn has_query(&self) -> bool;
        fn query(&self) -> String;
        // Each a `tristate` discriminant.
        fn case_sensitive(&self) -> u8;
        fn use_regex(&self) -> u8;
        fn all_files(&self) -> u8;
        fn has_drawer(&self) -> bool;
        fn drawer_open(&self) -> bool;
        fn drawer_share(&self) -> f64;
        // The tab as `app_state::restored_tab` restores it: missing files become empty panes.
        fn restored(&self) -> FfiAppTab;
        // An owned copy of the tab as saved, which a launch keeps to hand core as its seed.
        fn owned(&self) -> FfiAppTab;
    }

    extern "Rust" {
        type FfiAppNode;

        // Whether this node is a pane (vs. a layout). A field that does not apply reads 0 or "".
        fn is_pane(&self) -> bool;
        // A `pane_kind` discriminant.
        fn kind(&self) -> u8;
        fn path(&self) -> String;
        fn has_cursor(&self) -> bool;
        fn cursor_line(&self) -> u32;
        fn cursor_col(&self) -> u32;
        fn has_top_line(&self) -> bool;
        fn top_line(&self) -> u32;
        // Whether the edit pane edits in place.
        fn in_place(&self) -> bool;
        fn has_scroll(&self) -> bool;
        fn scroll(&self) -> f64;
        // An `orientation` discriminant (0 = horizontal, 1 = vertical).
        fn orientation(&self) -> u8;
        fn child_count(&self) -> u32;
        // The weight of child `index` (0.0 out of range).
        fn weight(&self, index: u32) -> f64;
        // Child `index` (an empty edit pane out of range).
        fn child(&self, index: u32) -> FfiAppNode;
    }

    extern "Rust" {
        type FfiProjectState;

        // Whether the directory has a project state; every other field reads 0 when false.
        fn found(&self) -> bool;
        fn has_position(&self) -> bool;
        fn x(&self) -> f64;
        fn y(&self) -> f64;
        fn width(&self) -> f64;
        fn height(&self) -> f64;
        fn tab(&self) -> FfiAppTab;
    }

    extern "Rust" {
        type FfiProjectTab;

        // Whether a tab is open on the directory; `window` and `tab` read 0 when false.
        fn found(&self) -> bool;
        // The window's index in the scratch, frontmost first.
        fn window(&self) -> u32;
        // The tab's index in that window, in tab-bar order.
        fn tab(&self) -> u32;
    }

    extern "Rust" {
        // Clears the app-state scratch: the window state, its recency and the node stack. A
        // window's tabs are core tabs, named by ID, and whole tabs, saved tabs no core holds.
        fn wolf_ffi_app_state_begin();
        // Pushes window `id`, a fresh ID when it does not parse; x and y are dropped when
        // `has_position` is false.
        fn wolf_ffi_app_state_add_window(
            id: String,
            has_position: bool,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
            active_tab: u32,
        );
        // Sets the last window's `minimized`; a no-op with no window.
        fn wolf_ffi_app_state_window_minimized(minimized: bool);
        // Pushes the tab of the core with ID `tab_id` onto the last window; an ID that does not
        // parse names no tab.
        fn wolf_ffi_app_state_add_core_tab(tab_id: String);
        // Pushes whole tab `id`, a saved tab no core holds, onto the last window, a fresh ID when
        // `id` does not parse; each reference is a `pane_ref` kind and an index.
        fn wolf_ffi_app_state_add_tab(
            id: String,
            directory: String,
            sidebar_visible: bool,
            focused_kind: u8,
            focused_index: u32,
            zoomed_kind: u8,
            zoomed_index: u32,
        );
        // Pushes `tab` onto the last window whole, as the store read it: a saved tab no core
        // holds, such as an orphan of the launch.
        fn wolf_ffi_app_state_add_loaded_tab(tab: &FfiAppTab);
        // Sets the last tab's sidebar mode (`sidebar_mode`), query and toggles.
        fn wolf_ffi_app_state_tab_sidebar(
            mode: u8,
            query: String,
            case_sensitive: bool,
            use_regex: bool,
            all_files: bool,
        );
        // Sets the last tab's drawer.
        fn wolf_ffi_app_state_tab_drawer(open: bool, share: f64);
        // Pushes a pane (`pane_kind`) weighing `weight` in its parent: a post-order replay.
        fn wolf_ffi_app_state_push_pane(kind: u8, path: String, weight: f64);
        // Sets the cursor and top line of the pane just pushed, when it is an edit pane.
        fn wolf_ffi_app_state_pane_cursor(line: u32, col: u32, top_line: u32);
        // Sets the scroll of the pane just pushed, when it is a preview pane.
        fn wolf_ffi_app_state_pane_scroll(scroll: f64);
        // Marks the pane just pushed as editing in place, when it is an edit pane.
        fn wolf_ffi_app_state_pane_in_place();
        // Pops `child_count` nodes into a layout (`orientation`) weighing `weight`.
        fn wolf_ffi_app_state_push_layout(orientation: u8, child_count: u32, weight: f64);
        // Moves the one remaining node to the last window's last tab's root.
        fn wolf_ffi_app_state_commit_root();
        // Appends a tab index to the last window's recency, most recent first.
        fn wolf_ffi_app_state_push_recency(tab: u32);
        // Submits the scratch windows with their recency to the shared app-state store, which
        // joins each core tab with the tab that core posts.
        fn wolf_ffi_app_state_commit();
        // Blocks until the pending app-state write is attempted (bounded by
        // `STATE_FLUSH_TIMEOUT`); true when all flushed in time or no store exists.
        fn wolf_ffi_app_state_flush() -> bool;
        // The saved window state, for launch; empty when nothing was saved or readable.
        fn wolf_ffi_app_state_window_state() -> FfiAppState;
        // `directory`'s project state, for Open Folder, which marks it used.
        fn wolf_ffi_app_state_project_state(directory: String) -> FfiProjectState;
        // The tab Open Folder focuses for `directory`, by `app_state::project_tab` over the
        // scratch and its recency. Clears nothing and never opens the store.
        fn wolf_ffi_app_state_project_tab(directory: String) -> FfiProjectTab;
        // `file`'s project directory, by `file_open::project_directory` over the directories of
        // every scratch tab. Reads the scratch only.
        fn wolf_ffi_app_state_project_directory(file: String) -> String;
        // Records the window holding the keyboard in the shared store, "" for none. Saves
        // nothing.
        fn wolf_ffi_app_state_set_focused(window: String);
        // The session tab `tab_id` names in the shared store, "" for none: the one its reference
        // was read with, after `wolf_ffi_app_state_window_state`.
        fn wolf_ffi_app_state_tab_session(tab_id: String) -> String;
        // The machine of tab `tab_id`'s session in the shared store, "" for this one.
        fn wolf_ffi_app_state_tab_machine(tab_id: String) -> String;
        // Makes tab `tab_id` name `session`, a session server's, whose row and project state the
        // store then never writes.
        fn wolf_ffi_app_state_serve_tab(tab_id: String, session: String);
        // Whether `session` runs inside the app: a folder tab of the shared store holds it, and no
        // session server serves that tab.
        fn wolf_ffi_app_state_runs_inside(session: String) -> bool;
    }

    extern "Rust" {
        type FfiOpenItem;

        // An `open_kind` discriminant.
        fn kind(&self) -> u8;
        // The resolved path; "" for an activate request.
        fn path(&self) -> String;
        // The request's WOLF_SESSION_ID, lowercase; "" when it carried none.
        fn session_id(&self) -> String;
        // Whether the item still holds a `wolf --wait`, for `WolfCoreHandle::wait_on`.
        fn waits(&self) -> bool;
        // A `window_command` discriminant; OPEN for an open request.
        fn command(&self) -> u8;
        // The command's window ID, lowercase; "" when it names none.
        fn command_window(&self) -> String;
        // The command's tab ID, lowercase; "" when it names none.
        fn command_tab(&self) -> String;
        // The session a new-window or new-tab attaches, lowercase; "" when it names none.
        fn command_session(&self) -> String;
        // The directory a new-window or new-tab opens, absolute; "" when it names none.
        fn command_dir(&self) -> String;
        // The machine an open request's path, or a new-window's or new-tab's session or directory,
        // is on; "" for this machine.
        fn machine(&self) -> String;
        // Whether focus-tab focuses its window; true for every other item.
        fn focus_window(&self) -> bool;
        // Answers the command `done` with the window, tab and attached session it acted on, ""
        // for none.
        fn answer(&self, window: String, tab: String, session: String);
        // Answers the command `not-found`.
        fn answer_not_found(&self, message: String);
        // Answers the command `refused`.
        fn answer_refused(&self, message: String);
    }

    extern "Rust" {
        // Binds the process-wide open listener in `state_dir`, or core's state dir when it is "",
        // dropping a listener already bound first. "" on success, else the error's message.
        fn wolf_ffi_open_listen(state_dir: String) -> String;
        // Drops the listener, which removes its socket. A no-op with none.
        fn wolf_ffi_open_stop();
        // The requests taken since the last drain, in arrival order; empty with no listener.
        // Take the items with `pop()`: iterating borrows them, and the vec's drop ends each wait.
        fn wolf_ffi_open_drain() -> Vec<FfiOpenItem>;
        // `path` resolved as a request with no session ID, which is Finder's route; "" activates.
        fn wolf_ffi_open_item(path: String) -> FfiOpenItem;
        // Has the bound listener answer list- and get- from the shared app-state store. A no-op
        // with no listener or no store.
        fn wolf_ffi_open_answer_windows();
    }

    extern "Rust" {
        type FfiFrame;

        fn cols(&self) -> u16;
        fn rows(&self) -> u16;
        fn cursor_row(&self) -> u16;
        fn cursor_col(&self) -> u16;
        fn cursor_shape(&self) -> u8;
        fn cursor_cell_percentage(&self) -> u32;
        fn cursor_visible(&self) -> bool;
        // The grid id this frame was packed from.
        fn grid_id(&self) -> u64;
        // The grid id the cursor currently lives on (at pack time), so a pane can
        // tell whether the cursor belongs to it even when it is not its own grid.
        fn cursor_grid(&self) -> u64;
        fn default_fg(&self) -> FfiColor;
        fn default_bg(&self) -> FfiColor;
        // Reverse-video cursor colors, as two scalar accessors because swift-bridge does not emit
        // `Vec` support for transparent structs.
        fn cursor_fill(&self) -> FfiColor;
        fn cursor_glyph(&self) -> FfiColor;
        // The flat, row-major grid of resolved cells (`cols * rows` entries).
        // `FfiCell` is opaque (Vec support is generated for opaque types).
        fn cells(&self) -> Vec<FfiCell>;
        // The viewport's first visible buffer line (0-based, per `win_viewport`); 0 when no window.
        fn topline(&self) -> u64;
        // One past the viewport's last visible buffer line; 0 when no window.
        fn botline(&self) -> u64;
        // The cursor's buffer line; 0 when no window.
        fn curline(&self) -> u64;
        // The buffer's total line count; 0 when no window.
        fn linecount(&self) -> u64;
    }

    extern "Rust" {
        type FfiCell;

        // The displayed text (one grapheme cluster), empty for a wide-char
        // trailing placeholder or a never-painted cell.
        fn text(&self) -> String;
        // Resolved foreground color.
        fn fg(&self) -> FfiColor;
        // Resolved background color.
        fn bg(&self) -> FfiColor;
        // Resolved special (underline) color.
        fn special(&self) -> FfiColor;
        // Packed style flags (bold/italic/underline/undercurl/strikethrough).
        fn flags(&self) -> u8;
    }

    extern "Rust" {
        type FfiGridFrame;

        // The `seq` of the flush at which anything in the grid last changed; 0 for the empty frame.
        fn stamp(&self) -> u64;
        fn cols(&self) -> u16;
        fn rows(&self) -> u16;
        // The `seq` of the flush at which `row` last changed; 0 out of range.
        fn row_version(&self, row: u16) -> u64;
        // Row `row` resolved into flat per-cell arrays; empty out of range.
        fn row(&self, row: u16) -> FfiGridRow;
        // The cursor, read from the snapshot the frame was taken from.
        fn cursor(&self) -> FfiGridCursor;
    }

    extern "Rust" {
        type FfiGridRow;

        // The cells' text joined, left to right; an empty cell adds nothing.
        fn text(&self) -> String;
        // Per cell, its end byte offset in `text`; a cell starts where the previous one ends.
        fn text_ends(&self) -> Vec<u32>;
        // Per cell, the resolved colours, each packed per `mod packed_color`.
        fn fg(&self) -> Vec<u32>;
        fn bg(&self) -> Vec<u32>;
        fn special(&self) -> Vec<u32>;
        // Per cell, the `mod flag` bits.
        fn flags(&self) -> Vec<u8>;
    }

    extern "Rust" {
        type FfiLayoutIntent;

        // The intent kind (`intent_kind::SPLIT` / `FOCUS_DIR` / `DRAWER_OPEN`).
        fn kind(&self) -> u8;
        // For a SPLIT: the orientation (`orientation::HORIZONTAL` / `VERTICAL`);
        // 0 for a FOCUS_DIR / DRAWER_OPEN.
        fn orientation(&self) -> u8;
        // For a FOCUS_DIR: the direction (`focus_dir::LEFT` / `RIGHT` / `UP` /
        // `DOWN`); 0 for a SPLIT / DRAWER_OPEN.
        fn dir(&self) -> u8;
        // The origin window handle (current before the split / when the chord
        // fired); 0 for a DRAWER_OPEN.
        fn from(&self) -> i64;
        // For a SPLIT: the new window handle; for a DRAWER_OPEN: the new drawer
        // window handle; 0 for a FOCUS_DIR.
        fn win(&self) -> i64;
    }

    extern "Rust" {
        type FfiPaneLayout;

        // 0 before anything is published, then one more per published change.
        fn version(&self) -> u64;
        // Per tree node in pre-order, a split before its children: a leaf's pane id, 0 for a split.
        fn node_panes(&self) -> Vec<u64>;
        // Per node: a split's `orientation` discriminant, 0 for a leaf.
        fn node_orientations(&self) -> Vec<u8>;
        // Per node: a split's child count, 0 for a leaf.
        fn node_children(&self) -> Vec<u32>;
        // Per node: its weight in its parent split, 1 for the root.
        fn node_weights(&self) -> Vec<f64>;
        // The drawer's, the active and the zoomed pane's id; 0 for none.
        fn drawer(&self) -> u64;
        fn active(&self) -> u64;
        fn zoomed(&self) -> u64;
        // The drawer's share of the pane area's height.
        fn drawer_share(&self) -> f64;
        // Per bound pane, the tree's leaves depth-first then the drawer: its id, window, grid and
        // terminal session, 0 for no grid or session.
        fn pane_ids(&self) -> Vec<u64>;
        fn pane_wins(&self) -> Vec<i64>;
        fn pane_grids(&self) -> Vec<u64>;
        fn pane_terminals(&self) -> Vec<u64>;
        // Per bound pane, as above: its preview theme's name, "" until it first shows a page.
        fn pane_themes(&self) -> Vec<String>;
        // The default theme's name, "" until core has read it.
        fn default_theme(&self) -> String;
        // Per bound pane, as above: whether it is an edit pane that edits in place.
        fn pane_in_place(&self) -> Vec<bool>;
        // Every theme a pane may take, Traditional first, by name and by display name.
        fn theme_names(&self) -> Vec<String>;
        fn theme_titles(&self) -> Vec<String>;
        // A `restore_phase` discriminant.
        fn restore(&self) -> u8;
    }

    extern "Rust" {
        // A free fn needing no live core: the fewest columns a resize leaves either side of a
        // divider, `wolf_core::MIN_PANE_COLS`.
        fn wolf_ffi_min_pane_cols() -> u16;
        // A free fn needing no live core: the fewest rows a resize leaves either side of a
        // divider, the drawer's included, `wolf_core::MIN_PANE_ROWS`.
        fn wolf_ffi_min_pane_rows() -> u16;
        // A free fn needing no live core: the column stride of the preview's position markers,
        // `wolf_core::MARKER_COLUMN_STRIDE`.
        fn wolf_ffi_marker_column_stride() -> u32;
        // A free fn needing no live core: the URL scheme a preview's base and images use.
        fn wolf_ffi_preview_scheme() -> String;
        // A free fn needing no live core: the JavaScript of the preview's patch rule that an
        // in-place update wraps, `wolf_core::markdown::PREVIEW_PATCH_JS`.
        fn wolf_ffi_preview_patch_js() -> String;
        // A free fn needing no live core: core's classification of a link clicked in a preview,
        // `uri` as the web view resolved it, `source_path` the file the pane previews.
        fn wolf_ffi_classify_preview_link(uri: String, source_path: String) -> FfiPreviewLink;
        // A free fn needing no live core: the custom properties that carry the editor's cells to
        // a preview page in theme `theme`, a `pane_themes` name, or "" for a theme that reads none.
        fn wolf_ffi_editor_cell_properties(
            theme: String,
            font_size: f64,
            cell_height: f64,
        ) -> String;
        // A free fn needing no live core: the zoom a page in theme `theme`, a `pane_themes` name,
        // is drawn at for its tab's font scale `scale`.
        fn wolf_ffi_page_zoom(theme: String, scale: f64) -> f64;
        // A free fn needing no live core, which the app does not call: the script a stylesheet
        // test runs in a loaded preview page, `MEASURE_SCRIPT` of wolf-core's `dom_metrics`.
        fn wolf_ffi_dom_measure_script() -> String;
        // A free fn needing no live core, which the app does not call: the file stem of each
        // stylesheet fixture `wolf_ffi_dom_fixture` serves.
        fn wolf_ffi_dom_fixture_names() -> Vec<String>;
        // A free fn needing no live core, which the app does not call: the text of stylesheet
        // fixture `name`, a file stem of wolf-core's `tests/testdata/stylesheet/`, or "" for none.
        fn wolf_ffi_dom_fixture(name: String) -> String;
        // A free fn needing no live core, which the app does not call: the style element's text
        // in the head of the theme of stylesheet fixture `name`, or "" for none.
        fn wolf_ffi_dom_fixture_style(name: String) -> String;
        // A free fn needing no live core, which the app does not call: a line per violation of
        // fixture `fixture` that `check` finds in `metrics`, or one saying why it judged nothing.
        fn wolf_ffi_dom_check(fixture: String, metrics: String) -> Vec<String>;
        // A free fn needing no live core, which the app does not call: the script a stylesheet
        // test runs in a loaded preview page to time its swaps, `script` of wolf-core's `swap_metrics`.
        fn wolf_ffi_swap_script() -> String;
        // A free fn needing no live core, which the app does not call: no line when `check` of
        // wolf-core's `swap_metrics` passes `reading`, else the line it fails it with.
        fn wolf_ffi_swap_check(reading: String) -> Vec<String>;
        // A free fn needing no live core: the active range's page logic, `ACTIVE_RANGE_SCRIPT`
        // of wolf-core's `active_range`.
        fn wolf_ffi_active_range_script() -> String;
        // A free fn needing no live core, which the app does not call: the file stem of each
        // active-range fixture `wolf_ffi_active_range_fixture` serves.
        fn wolf_ffi_active_range_fixture_names() -> Vec<String>;
        // A free fn needing no live core, which the app does not call: the text of active-range
        // fixture `name`, a file stem of wolf-core's `tests/testdata/active-range/`, or "".
        fn wolf_ffi_active_range_fixture(name: String) -> String;
        // A free fn needing no live core, which the app does not call: the scenario script of
        // active-range fixture `name`, or "" for none or for a fixture that does not parse.
        fn wolf_ffi_active_range_scenario(name: String) -> String;
        // A free fn needing no live core, which the app does not call: a line per violation of
        // fixture `fixture` that `check` finds in `readings`, or one saying why it judged nothing.
        fn wolf_ffi_active_range_check(fixture: String, readings: String) -> Vec<String>;
        // A free fn needing no live core, which the app does not call: the script of wolf-core's
        // parts check `check`, `tree`, `layout` or `cost`, or "" for another name.
        fn wolf_ffi_parts_script(check: String) -> String;
        // A free fn needing no live core, which the app does not call: no line when wolf-core's
        // parts check `check` passes `reading`, else the line it fails it with.
        fn wolf_ffi_parts_check(check: String, reading: String) -> Vec<String>;
        // A free fn needing no live core, which the app does not call: the script of wolf-core's
        // call check `check`, `cost`, `swap` or `patch-` and a patch check's group, else "".
        fn wolf_ffi_calls_script(check: String) -> String;
        // A free fn needing no live core, which the app does not call: no line when wolf-core's
        // call check `check` passes `reading`, else the line it fails it with.
        fn wolf_ffi_calls_check(check: String, reading: String) -> Vec<String>;
        // A free fn needing no live core, which the app does not call: the page core composes for
        // Markdown `source` under `root_style` in theme `theme`, which tools/webview-probe.sh loads.
        fn wolf_ffi_markdown_page(source: String, root_style: String, theme: String) -> String;
        // A free fn needing no live core: the lowest code point `wolf_ffi_cell_shapes` draws,
        // `wolf_core::FIRST_SHAPED_CHAR`.
        fn wolf_ffi_cell_shapes_first() -> u32;
        // A free fn needing no live core: the shapes core draws `code_point` with in a cell of
        // the given device-pixel size, which a front-end caches rather than asking per cell.
        fn wolf_ffi_cell_shapes(
            code_point: u32,
            width: f64,
            height: f64,
            underline_thickness: f64,
        ) -> FfiCellShapes;
    }

    extern "Rust" {
        type FfiCommand;

        // The command kind, a `command_kind` constant.
        fn kind(&self) -> u8;
    }

    extern "Rust" {
        // A free fn needing no live core: one past the highest `command_kind`, a command's or a
        // retired one.
        fn wolf_ffi_command_kind_end() -> u8;
        // A free fn needing no live core: whether `kind` is a retired `command_kind`, one no
        // command holds and none ever will.
        fn wolf_ffi_command_kind_retired(kind: u8) -> bool;
        // A free fn needing no live core: the `command_kind` of registry id `id`, or
        // `u8::MAX` when no command has that id.
        fn wolf_ffi_command_kind(id: String) -> u8;
        // A free fn needing no live core: the name of every discriminant module, in
        // declaration order.
        fn wolf_ffi_discriminant_tables() -> Vec<String>;
        // A free fn needing no live core: the names of discriminant module `table`'s constants,
        // in declaration order, or none when no module has that name.
        fn wolf_ffi_discriminant_names(table: String) -> Vec<String>;
        // A free fn needing no live core: the value of constant `name` of discriminant module
        // `table`, or `u32::MAX` when it has none by that name.
        fn wolf_ffi_discriminant(table: String, name: String) -> u32;
    }

    extern "Rust" {
        type FfiCommandPalette;

        // Adds one other open window (the caller excludes the current one): `index` is its raise
        // target, `cwd` its working directory ("" for an empty-state window, shown as "Untitled").
        fn add_window(&self, index: u16, cwd: String);
        // The top `max` rows for `query`: static commands (minus CommandPalette), added windows and
        // recent folders, ranked MRU-first via `wolf_core::rank_palette`.
        fn ranked(&self, query: String, max: usize) -> Vec<FfiCommandRow>;
        // Records `key` (a row's `mru_key`) into the global command MRU on
        // activation, so it floats to the top of a later `ranked("")`.
        fn record(&self, key: String);
    }

    extern "Rust" {
        type FfiCommandRow;

        // The label shown in the palette (and ranked against the query).
        fn display(&self) -> String;
        // The row kind (`palette_row_kind::STATIC_COMMAND` / `SWITCH_WINDOW` /
        // `OPEN_RECENT`).
        fn row_kind(&self) -> u8;
        // For a `STATIC_COMMAND` row: the `command_kind` discriminant to dispatch; 0 for a
        // dynamic row.
        fn command_kind(&self) -> u8;
        // For a SWITCH_WINDOW row: the raise-target window index; 0 otherwise.
        fn window_index(&self) -> u16;
        // For an OPEN_RECENT row: the folder's path on its machine; `""` otherwise.
        fn path(&self) -> String;
        // For an OPEN_RECENT row: the folder's machine, by the name given to `ssh`; `""` for one of
        // this machine and for every other row.
        fn machine(&self) -> String;
        // The opaque MRU key handed back to `record` on activation.
        fn mru_key(&self) -> String;
    }

    extern "Rust" {
        type FfiBufferPicker;

        // The top `max` rows for `query`, ordered by use stamp among matches via `rank_buffers` over
        // the `buffer_picker()` snapshot; an empty query lists all, current buffer at row 0.
        fn ranked(&self, query: String, max: usize) -> Vec<FfiBufferRow>;
    }

    extern "Rust" {
        type FfiBufferRow;

        // The Neovim buffer handle to switch to (passed to
        // `WolfCoreHandle::switch_buffer`).
        fn bufnr(&self) -> i64;
        // The cwd-relative (or absolute / `[No Name]`) display label, also the
        // string ranked against the query.
        fn display(&self) -> String;
        // Whether the buffer has unsaved modifications (for the row chrome).
        fn modified(&self) -> bool;
    }

    extern "Rust" {
        type FfiWinInfo;

        // The grid id this window draws into (`>= 2` for editor windows).
        fn grid(&self) -> u64;
        // The Neovim window handle, as an `i64`.
        fn win(&self) -> i64;
        // Whether the window is currently hidden.
        fn hidden(&self) -> bool;
    }

    extern "Rust" {
        type FfiPaneStatus;

        // `PaneStatus::filename` of the pane.
        fn filename(&self) -> String;
        // `PaneStatus::display_path` of the pane.
        fn display_path(&self) -> String;
        // The buffer's raw ABSOLUTE path (never relativized; empty for an unnamed
        // buffer). The macOS front-end persists it as a pane-layout leaf path.
        fn abs_path(&self) -> String;
    }

    extern "Rust" {
        type FfiWinBuffer;

        // Whether core's `win_buffers` map has the window.
        fn reported(&self) -> bool;
        // The buffer's absolute path; empty when unnamed or not reported.
        fn abs_path(&self) -> String;
        // The session the window shows as a terminal pane; 0 for none or not reported.
        fn terminal(&self) -> u64;
    }

    extern "Rust" {
        type FfiWindowCursor;

        // Whether the window was found; every field reads 0 when not.
        fn found(&self) -> bool;
        // The 1-based cursor line.
        fn line(&self) -> u32;
        // The 0-based byte column of the cursor.
        fn col(&self) -> u32;
        // The 1-based first visible line.
        fn top_line(&self) -> u32;
    }

    extern "Rust" {
        type FfiCmdline;

        // Whether a command line is currently showing.
        fn active(&self) -> bool;
        // The first character of the command line (`:` / `/` / `?`), or "".
        fn firstc(&self) -> String;
        // The prompt string for an input prompt (`input()`), or "".
        fn prompt(&self) -> String;
        // The command-line text (the content chunks flattened; without firstc).
        fn text(&self) -> String;
        // The cursor position, as a BYTE offset into `text`.
        fn pos(&self) -> u32;
        // The indent (from a continued `:function` block); usually 0.
        fn indent(&self) -> u32;
        // The command-line recursion level (1 for a top-level command line).
        fn level(&self) -> u32;
    }

    extern "Rust" {
        type FfiPum;

        // Whether the completion popup is currently showing.
        fn visible(&self) -> bool;
        // The selected item index, or -1 for none.
        fn selected(&self) -> i64;
        // The anchor grid (-1 = anchored to the command line).
        fn anchor_grid(&self) -> i64;
        // The anchor row.
        fn anchor_row(&self) -> i64;
        // The anchor column (a BYTE offset into the cmdline text when
        // `anchor_grid == -1`).
        fn anchor_col(&self) -> i64;
        // The completion items. `FfiPumItem` is opaque so a `Vec` is supported.
        fn items(&self) -> Vec<FfiPumItem>;
    }

    extern "Rust" {
        type FfiPumItem;

        // The completion word (the primary label shown + inserted).
        fn word(&self) -> String;
        // The single-letter kind hint (`f`, `v`, ...), or "".
        fn kind(&self) -> String;
        // Extra menu text, or "".
        fn menu(&self) -> String;
        // Documentation / preview text, or "".
        fn info(&self) -> String;
    }

    extern "Rust" {
        type FfiToast;

        // Whether the toast is currently showing.
        fn visible(&self) -> bool;
        // The last message's kind (`emsg`, `echomsg`, `list_cmd`, ...), or "".
        fn kind(&self) -> String;
        // Every message's lines flattened in order. `FfiToastLine` is opaque so a
        // `Vec` is supported.
        fn lines(&self) -> Vec<FfiToastLine>;
        // The toast's background, `NormalFloat`'s else `Normal`'s; unset while neither is known.
        fn bg(&self) -> FfiColor;
    }

    extern "Rust" {
        type FfiToastLine;

        // The styled chunks of this line. `FfiToastChunk` is opaque so a `Vec` is
        // supported.
        fn chunks(&self) -> Vec<FfiToastChunk>;
    }

    extern "Rust" {
        type FfiToastChunk;

        // The chunk's text.
        fn text(&self) -> String;
        // The foreground color, RESOLVED in Rust over `NormalFloat`'s.
        fn fg(&self) -> FfiColor;
        // The background color, RESOLVED in Rust over `NormalFloat`'s.
        fn bg(&self) -> FfiColor;
        // The special (underline) color, RESOLVED in Rust.
        fn special(&self) -> FfiColor;
        // Packed style flags (bold/italic/underline/undercurl/strikethrough).
        fn flags(&self) -> u8;
    }
}

// --- Wake registration (Swift-free; see the crate docs) ---

/// The C ABI of the front-end wake callback. It carries the firing core's
/// wake token, so a single process-global callback serving every core can route
/// each wake to the tab that owns the core WITHOUT clobbering.
type WakeCallback = extern "C" fn(u64);

/// The next wake token to mint. Starts at 1 (0 is reserved as a "no core" /
/// unset sentinel on the Swift side); [`wolf_ffi_start`] `fetch_add`s one per
/// core so every live core has a distinct token.
static NEXT_WAKE_TOKEN: AtomicU64 = AtomicU64::new(1);

/// The globally-registered wake callback, or null when none is registered (the
/// Rust integration test path). Stored as a raw pointer in an [`AtomicPtr`].
static WAKE_FN: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Registers (or, with `None`, clears) the front-end wake callback.
///
/// Swift's `WakeBridge` calls this once at startup with a thunk that does
/// `DispatchQueue.main.async { … setNeedsDisplay … }`. Declared `extern "C"` with
/// a hand-written C header (`generated/wolf_ffi_wake.h`) rather than through the
/// swift-bridge module so there is no `extern "Swift"` symbol for a Rust-only
/// build to leave unresolved.
///
/// # Safety
///
/// `wake`, if `Some`, must be a valid `extern "C" fn(u64)` that is safe to call
/// from any thread: core fires the wake on whichever thread made the change, a
/// tokio worker for a flush, a terminal session's `wolf-term-<id>` reader thread for
/// its frames, or the caller's own inside a core call.
#[no_mangle]
pub extern "C" fn wolf_ffi_set_wake(wake: Option<WakeCallback>) {
    guarded(None, (), || {
        let ptr = wake.map_or(std::ptr::null_mut(), |f| f as *mut ());
        WAKE_FN.store(ptr, Ordering::Release);
    })
}

/// Builds the [`WakeFn`] core invokes on flush: it loads the registered callback
/// and calls it with this core's `token`, or does nothing if none is registered.
/// Captures only the `token` (a `u64`), so it is `Send + Sync` as `WakeFn`
/// requires.
fn registered_wake(token: u64) -> WakeFn {
    Arc::new(move || {
        let ptr = WAKE_FN.load(Ordering::Acquire);
        if !ptr.is_null() {
            // SAFETY: `ptr` was set from a valid `extern "C" fn(u64)` by
            // `wolf_ffi_set_wake`; a non-null value is always such a pointer.
            let f: WakeCallback = unsafe { std::mem::transmute::<*mut (), WakeCallback>(ptr) };
            f(token);
        }
    })
}

/// The globally-registered file-search wake callback, or null when none is
/// registered (the Rust integration-test path). Stored as a raw pointer in an
/// [`AtomicPtr`], exactly like [`WAKE_FN`] but for the picker's traversal-batch
/// wakes.
static FILESEARCH_WAKE_FN: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Registers (or, with `None`, clears) the front-end's file-search wake callback.
///
/// Swift's `PickerWakeBridge` calls this once at startup with a thunk that does
/// `DispatchQueue.main.async { … picker.refresh() … }`. A second registered
/// `extern "C"` callback alongside [`wolf_ffi_set_wake`], declared in the
/// hand-written `generated/wolf_ffi_wake.h`, so a Rust-only build leaves no
/// `extern "Swift"` symbol unresolved.
///
/// # Safety
///
/// `wake`, if `Some`, must be a valid `extern "C" fn(u64)` that is safe to call
/// from any thread (core fires the wake from its tokio worker thread).
#[no_mangle]
pub extern "C" fn wolf_ffi_set_filesearch_wake(wake: Option<WakeCallback>) {
    guarded(None, (), || {
        let ptr = wake.map_or(std::ptr::null_mut(), |f| f as *mut ());
        FILESEARCH_WAKE_FN.store(ptr, Ordering::Release);
    })
}

/// Builds the [`WakeFn`] core invokes on each file-search traversal batch: it
/// loads the registered file-search callback and calls it with this core's
/// `token`, or does nothing if none is registered. Captures only the `token` (a
/// `u64`), so it is `Send + Sync` as `WakeFn` requires.
fn registered_filesearch_wake(token: u64) -> WakeFn {
    Arc::new(move || {
        let ptr = FILESEARCH_WAKE_FN.load(Ordering::Acquire);
        if !ptr.is_null() {
            // SAFETY: `ptr` was set from a valid `extern "C" fn(u64)` by `wolf_ffi_set_filesearch_wake`;
            // a non-null value is always such a pointer.
            let f: WakeCallback = unsafe { std::mem::transmute::<*mut (), WakeCallback>(ptr) };
            f(token);
        }
    })
}

/// The globally-registered file-TREE wake callback, or null when none is
/// registered (the Rust integration-test path). Stored as a raw pointer in an
/// [`AtomicPtr`], a sibling of [`WAKE_FN`] feeding the sidebar's own long-lived
/// [`FileSearch`] traversal-batch wakes.
static TREE_WAKE_FN: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Registers (or, with `None`, clears) the front-end's file-TREE wake callback.
///
/// Swift's `TreeWakeBridge` calls this once at startup with a thunk that does
/// `DispatchQueue.main.async { … tree.refresh() … }`. A third registered
/// `extern "C"` callback alongside [`wolf_ffi_set_wake`] and
/// [`wolf_ffi_set_filesearch_wake`], declared in the hand-written
/// `generated/wolf_ffi_wake.h`, so a Rust-only build leaves no `extern "Swift"`
/// symbol unresolved.
///
/// # Safety
///
/// `wake`, if `Some`, must be a valid `extern "C" fn(u64)` that is safe to call
/// from any thread (core fires the wake from its tokio worker thread).
#[no_mangle]
pub extern "C" fn wolf_ffi_set_tree_wake(wake: Option<WakeCallback>) {
    guarded(None, (), || {
        let ptr = wake.map_or(std::ptr::null_mut(), |f| f as *mut ());
        TREE_WAKE_FN.store(ptr, Ordering::Release);
    })
}

/// Builds the [`WakeFn`] core invokes on each file-tree traversal batch: it loads
/// the registered tree callback and calls it with this core's `token`, or does
/// nothing if none is registered. Captures only the `token` (a `u64`), so it is
/// `Send + Sync` as `WakeFn` requires.
fn registered_tree_wake(token: u64) -> WakeFn {
    Arc::new(move || {
        let ptr = TREE_WAKE_FN.load(Ordering::Acquire);
        if !ptr.is_null() {
            // SAFETY: `ptr` was set from a valid `extern "C" fn(u64)` by
            // `wolf_ffi_set_tree_wake`; a non-null value is always such a pointer.
            let f: WakeCallback = unsafe { std::mem::transmute::<*mut (), WakeCallback>(ptr) };
            f(token);
        }
    })
}

/// The globally-registered content-SEARCH wake callback, or null when none is
/// registered (the Rust integration-test path). Stored as a raw pointer in an
/// [`AtomicPtr`], a sibling of [`WAKE_FN`] feeding the sidebar search panel's
/// rg-streaming batch wakes.
static SEARCH_WAKE_FN: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Registers (or, with `None`, clears) the front-end's content-search wake
/// callback.
///
/// Swift's `SearchWakeBridge` calls this once at startup with a thunk that does
/// `DispatchQueue.main.async { … tabCore.onSearchWake() … }`. A fourth registered
/// `extern "C"` callback alongside [`wolf_ffi_set_wake`],
/// [`wolf_ffi_set_filesearch_wake`], and [`wolf_ffi_set_tree_wake`], declared in
/// the hand-written `generated/wolf_ffi_wake.h`, so a Rust-only build leaves no
/// `extern "Swift"` symbol unresolved.
///
/// # Safety
///
/// `wake`, if `Some`, must be a valid `extern "C" fn(u64)` that is safe to call
/// from any thread: core fires the wake from its worker thread for each batch,
/// and on the caller's thread when `start_search` finds `WOLF_RG_BIN` unset.
#[no_mangle]
pub extern "C" fn wolf_ffi_set_search_wake(wake: Option<WakeCallback>) {
    guarded(None, (), || {
        let ptr = wake.map_or(std::ptr::null_mut(), |f| f as *mut ());
        SEARCH_WAKE_FN.store(ptr, Ordering::Release);
    })
}

/// Builds the [`WakeFn`] core invokes on each content-search batch: it loads the
/// registered search callback and calls it with this core's `token`, or does
/// nothing if none is registered. Captures only the `token` (a `u64`), so it is
/// `Send + Sync` as `WakeFn` requires.
fn registered_search_wake(token: u64) -> WakeFn {
    Arc::new(move || {
        let ptr = SEARCH_WAKE_FN.load(Ordering::Acquire);
        if !ptr.is_null() {
            // SAFETY: `ptr` was set from a valid `extern "C" fn(u64)` by
            // `wolf_ffi_set_search_wake`; a non-null value is always such a pointer.
            let f: WakeCallback = unsafe { std::mem::transmute::<*mut (), WakeCallback>(ptr) };
            f(token);
        }
    })
}

// --- The open channel (`specs/cli-and-file-open.md` §2) ---

/// The globally-registered open-channel wake callback, or null when none is registered. A
/// sibling of [`WAKE_FN`], called with token `0`, since the listener is process-wide.
static OPEN_WAKE_FN: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// The process-wide listener [`wolf_ffi_open_listen`] binds, `None` when nothing listens.
static OPEN_LISTENER: Mutex<Option<OpenListener>> = Mutex::new(None);

/// Locks [`OPEN_LISTENER`], surviving a panic that poisoned it.
fn open_listener() -> std::sync::MutexGuard<'static, Option<OpenListener>> {
    OPEN_LISTENER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Registers (or, with `None`, clears) the front-end's open-channel wake callback.
///
/// Swift's `OpenWakeBridge` calls this once at startup with a thunk that hops to the main
/// queue and drains the taken requests. Declared in the hand-written
/// `generated/wolf_ffi_wake.h`, like [`wolf_ffi_set_wake`].
///
/// # Safety
///
/// `wake`, if `Some`, must be a valid `extern "C" fn(u64)` that is safe to call from any
/// thread: the listener calls it from a connection's thread.
#[no_mangle]
pub extern "C" fn wolf_ffi_set_open_wake(wake: Option<WakeCallback>) {
    guarded(None, (), || {
        let ptr = wake.map_or(std::ptr::null_mut(), |f| f as *mut ());
        OPEN_WAKE_FN.store(ptr, Ordering::Release);
    })
}

/// The [`WakeFn`] the listener calls after queueing each request: the registered open wake
/// with token `0`, or nothing when none is registered.
fn registered_open_wake() -> WakeFn {
    Arc::new(|| {
        let ptr = OPEN_WAKE_FN.load(Ordering::Acquire);
        if !ptr.is_null() {
            // SAFETY: `ptr` was set from a valid `extern "C" fn(u64)` by
            // `wolf_ffi_set_open_wake`; a non-null value is always such a pointer.
            let f: WakeCallback = unsafe { std::mem::transmute::<*mut (), WakeCallback>(ptr) };
            f(0);
        }
    })
}

/// Binds the process-wide [`OpenListener`] in `state_dir`, or in [`wolf_core::state_dir`]
/// when `state_dir` is `""`, and returns `""`; on failure, the error's message, with nothing
/// listening. A listener already bound is dropped first, so rebinding its own directory works.
#[must_use]
pub fn wolf_ffi_open_listen(state_dir: String) -> String {
    guarded(
        None,
        "binding the open listener panicked".to_owned(),
        || {
            let mut listener = open_listener();
            drop(listener.take());
            let dir = if state_dir.is_empty() {
                match wolf_core::state_dir() {
                    Some(dir) => dir,
                    None => return "cannot find Wolf's state directory".to_owned(),
                }
            } else {
                PathBuf::from(state_dir)
            };
            match OpenListener::bind(&dir, registered_open_wake()) {
                Ok(bound) => {
                    bound.take_window_commands();
                    *listener = Some(bound);
                    String::new()
                }
                Err(e) => e.to_string(),
            }
        },
    )
}

/// Drops the listener, which removes its socket file. A no-op with none.
pub fn wolf_ffi_open_stop() {
    guarded(None, (), || {
        let stopped = open_listener().take();
        drop(stopped);
    })
}

/// The requests and window commands the listener took since the last drain, in arrival
/// order, each request resolved through [`OpenRequest::target`] and holding its wait, each
/// command holding its answer. Empty with no listener.
///
/// Dropping an item that still holds a wait ends that wait with `1`, and one that holds an
/// unanswered command answers it `unreachable`, so a caller takes each item out of the vec,
/// rather than iterating it, before the vec drops.
#[must_use]
pub fn wolf_ffi_open_drain() -> Vec<FfiOpenItem> {
    guarded(None, Vec::new(), || {
        let queued = open_listener()
            .as_ref()
            .map(OpenListener::drain_queued)
            .unwrap_or_default();
        queued
            .into_iter()
            .map(|queued| match queued {
                Queued::Open(taken) => FfiOpenItem::of(&taken.request, taken.wait),
                Queued::Command(taken) => FfiOpenItem::of_command(taken),
            })
            .collect()
    })
}

/// Has the bound listener answer `list-` and `get-` from the shared app-state store. A no-op
/// with no listener or no store.
///
/// A call of its own rather than part of [`wolf_ffi_open_listen`], so that binding the listener
/// opens no store.
pub fn wolf_ffi_open_answer_windows() {
    guarded(None, (), || {
        if let (Some(listener), Some(store)) = (open_listener().as_ref(), shared_app_state()) {
            listener.answer_windows_from(store);
        }
    })
}

/// `path` resolved as a request with no session ID would be, which is how
/// `specs/cli-and-file-open.md` §7 has Finder's opens handled; `""` is an activate.
#[must_use]
pub fn wolf_ffi_open_item(path: String) -> FfiOpenItem {
    guarded(None, FfiOpenItem::activate(), || {
        let request = OpenRequest {
            path: (!path.is_empty()).then(|| PathBuf::from(path)),
            ..OpenRequest::default()
        };
        FfiOpenItem::of(&request, None)
    })
}

/// One drained request (opaque to Swift): a resolved open request, or a window command, which
/// [`FfiOpenItem::command`] tells apart.
pub struct FfiOpenItem {
    target: OpenTarget,
    session_id: Option<SessionId>,
    /// The machine of the request's path or the command's session or directory, `None` for
    /// this one.
    machine: Option<String>,
    /// Taken by [`WolfCoreHandle::wait_on`]; ends with `1` when the item drops holding it.
    wait: RefCell<Option<OpenWait>>,
    /// The window command, `None` for an open request, whose target is then its own.
    command: Option<WindowCommand>,
    /// The command's answer, taken when the item answers it; answers `unreachable` when the
    /// item drops holding it.
    reply: RefCell<Option<TakenCommand>>,
}

/// Returns the ancestor directory rel-paths of `rel_path`, from the cwd root down
/// to the node's parent (`"src/main.rs"` -> `["src"]`, `"README.md"` -> `[]`).
///
/// A free FFI fn (no live session required) delegating to
/// [`wolf_core::tree::ancestors_to_reveal`]; the sidebar calls it to learn which
/// ancestor dirs to expand before revealing the current file.
#[must_use]
pub fn wolf_ffi_ancestors_to_reveal(rel_path: String) -> Vec<String> {
    guarded(None, Vec::new(), || {
        wolf_core::tree::ancestors_to_reveal(&rel_path)
    })
}

// --- FfiConfig: the resolved user configuration (opaque to Swift) ---

/// The resolved user configuration (opaque to Swift; String-in-struct is not
/// supported for transparent bridge structs, so — like [`FfiFileEntry`] — this is
/// opaque with scalar/String accessors).
///
/// Built by [`wolf_ffi_load_config`] from [`wolf_core::WolfConfig`].
pub struct FfiConfig {
    font_family: String,
    font_size: f64,
    line_height: f64,
    appearance: u8,
    macos_option_as_alt: bool,
}

/// Loads the resolved user configuration, reading — or creating with defaults —
/// `wolf-config.yaml` in the platform preferences directory.
///
/// A free FFI fn (no live core required) delegating to [`wolf_core::config`]:
/// resolves [`preferences_dir`](wolf_core::preferences_dir) then
/// [`load_or_create`](wolf_core::load_or_create), falling back to
/// [`default_config`](wolf_core::default_config) when no preferences directory can
/// be resolved. Infallible across the bridge.
#[must_use]
pub fn wolf_ffi_load_config() -> FfiConfig {
    guarded(None, FfiConfig::of(wolf_core::default_config()), || {
        let config = wolf_core::preferences_dir()
            .map(|dir| wolf_core::load_or_create(&dir))
            .unwrap_or_else(wolf_core::default_config);
        *REMOTE_WOLF.lock().unwrap_or_else(PoisonError::into_inner) = config.remote_wolf.clone();
        FfiConfig::of(config)
    })
}

/// Returns [`wolf_core::FONT_LICENSE_NOTICES`] verbatim: the bundled fonts' licence
/// notices, which the macOS About panel shows as its credits.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_font_license_notices() -> String {
    guarded(None, String::new(), || {
        wolf_core::FONT_LICENSE_NOTICES.to_owned()
    })
}

/// Returns [`wolf_core::LIBRARY_LICENSE_NOTICES`] verbatim: the linked libraries'
/// licence notices, which the macOS About panel shows after the font notices.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_library_license_notices() -> String {
    guarded(None, String::new(), || {
        wolf_core::LIBRARY_LICENSE_NOTICES.to_owned()
    })
}

// --- The application-state surface: builder, submit and readers over `AppStateStore` ---

/// The process-wide application-state store, opened once over
/// [`wolf_core::state_dir`]: its unchanged-tree check is per store, so every
/// window shares one. `None` when no state dir resolved.
///
/// [`WolfCoreHandle::shutdown`] does not flush it: the final write is a front-end
/// step taken before any Neovim exits, through [`wolf_ffi_app_state_flush`].
static SHARED_APP_STATE: OnceLock<Option<AppStateStore>> = OnceLock::new();

/// Returns a clone of the process-wide [`AppStateStore`], opening it on first use.
fn shared_app_state() -> Option<AppStateStore> {
    SHARED_APP_STATE
        .get_or_init(|| wolf_core::state_dir().map(|dir| AppStateStore::open(&dir)))
        .clone()
}

/// The app-state builder's scratch: the window state, each window's recency, and
/// the `(node, weight)` stack one tab's tree is replayed onto in post order.
///
/// `cores[w][t]` says what tab `t` of window `w` is: `None` for a whole tab, else the core
/// tab's ID, `Some(None)` for an ID that did not parse. `state` holds a core tab as a tab with
/// directory `""` and nothing to restore, so the queries over the scratch see only whole tabs.
#[derive(Default)]
struct AppScratch {
    state: app::WindowState,
    cores: Vec<Vec<Option<Option<TabId>>>>,
    recency: Vec<Vec<usize>>,
    stack: Vec<(app::Node, f64)>,
}

impl AppScratch {
    /// The windows and recency to submit: whole tabs as [`app::TabEntry::Saved`], core tabs as
    /// [`app::TabEntry::Core`], and a core tab whose ID did not parse left out, with the active
    /// tab and the recency moved onto the entries left.
    fn entries(&self) -> (Vec<app::WindowEntry>, Vec<Vec<usize>>) {
        let mut windows = Vec::new();
        let mut recency = Vec::new();
        for (w, window) in self.state.windows.iter().enumerate() {
            let cores = self.cores.get(w).map_or(&[][..], Vec::as_slice);
            let mut index = Vec::with_capacity(window.tabs.len());
            let mut tabs = Vec::new();
            for (t, tab) in window.tabs.iter().enumerate() {
                let entry = match cores.get(t).copied().flatten() {
                    None => Some(app::TabEntry::Saved(tab.clone())),
                    Some(id) => id.map(app::TabEntry::Core),
                };
                index.push(entry.as_ref().map(|_| tabs.len()));
                tabs.extend(entry);
            }
            let new_index = |old: usize| index.get(old).copied().flatten();
            windows.push(app::WindowEntry {
                id: window.id,
                frame: window.frame,
                // Past the last entry when the selected tab was left out, so the join falls back
                // to the recency.
                active_tab: new_index(window.active_tab).unwrap_or(usize::MAX),
                minimized: window.minimized,
                tabs,
            });
            recency.push(
                self.recency
                    .get(w)
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .filter_map(|&old| new_index(old))
                    .collect(),
            );
        }
        (windows, recency)
    }
}

/// The process-wide app-state scratch. Driven from the AppKit main thread only, but
/// the lock keeps the free fns sound regardless.
static APP_SCRATCH: OnceLock<Mutex<AppScratch>> = OnceLock::new();

/// Locks the app-state scratch, initializing it empty on first use.
fn app_scratch() -> std::sync::MutexGuard<'static, AppScratch> {
    APP_SCRATCH
        .get_or_init(|| Mutex::new(AppScratch::default()))
        .lock()
        .expect("app-state scratch mutex poisoned")
}

/// An edit pane on no file, with nothing to restore.
fn empty_edit_pane() -> app::Pane {
    app::Pane::Edit {
        path: String::new(),
        cursor: None,
        top_line: None,
        in_place: false,
        theme: wolf_core::PreviewTheme::Traditional,
    }
}

/// Maps a `pane_ref` discriminant and its index to a reference; an unknown kind
/// maps to `None`.
fn pane_ref_from_ffi(kind: u8, index: u32) -> Option<app::PaneRef> {
    match kind {
        pane_ref::PANE => Some(app::PaneRef::Pane(index as usize)),
        pane_ref::DRAWER => Some(app::PaneRef::Drawer),
        _ => None,
    }
}

/// Clears the app-state scratch, starting a fresh window state.
///
/// The front-end then calls [`wolf_ffi_app_state_add_window`] per window, with its ID,
/// frontmost first, each followed by its tabs and the window's recency, then
/// [`wolf_ffi_app_state_commit`]. A tab a core holds goes by its ID through
/// [`wolf_ffi_app_state_add_core_tab`], since the core posts its own content. A saved tab no core
/// holds goes whole: one the store read, such as one read at launch whose core failed to start,
/// as read through [`wolf_ffi_app_state_add_loaded_tab`], and any other through
/// [`wolf_ffi_app_state_add_tab`] with its tree.
pub fn wolf_ffi_app_state_begin() {
    guarded(None, (), || *app_scratch() = AppScratch::default());
}

/// Pushes window `id` with an empty tab list and an empty recency list. An `id` that does not
/// parse, such as the `""` of a query that commits nothing, takes a fresh ID. `x` and `y`
/// are stored as `None` when `has_position` is false, which is written as `null`.
pub fn wolf_ffi_app_state_add_window(
    id: String,
    has_position: bool,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    active_tab: u32,
) {
    guarded(None, (), || {
        let mut scratch = app_scratch();
        scratch.state.windows.push(app::Window {
            id: WindowId::parse(&id).unwrap_or_else(WindowId::random),
            frame: app::Frame {
                x: has_position.then_some(x),
                y: has_position.then_some(y),
                width,
                height,
            },
            active_tab: active_tab as usize,
            tabs: Vec::new(),
            minimized: false,
        });
        scratch.cores.push(Vec::new());
        scratch.recency.push(Vec::new());
    })
}

/// Sets the last window's `minimized`. A no-op with no window.
pub fn wolf_ffi_app_state_window_minimized(minimized: bool) {
    guarded(None, (), || {
        if let Some(window) = app_scratch().state.windows.last_mut() {
            window.minimized = minimized;
        }
    })
}

/// Pushes the tab of the core with ID `tab_id` onto the last window: the tab that core posts,
/// which the store joins at the commit. An ID that does not parse names no tab, and the commit
/// leaves it out. A no-op with no window.
pub fn wolf_ffi_app_state_add_core_tab(tab_id: String) {
    guarded(None, (), || {
        let mut scratch = app_scratch();
        let AppScratch { state, cores, .. } = &mut *scratch;
        if let (Some(window), Some(cores)) = (state.windows.last_mut(), cores.last_mut()) {
            window.tabs.push(app::Tab {
                id: TabId::random(),
                directory: String::new(),
                content: app::TabContent::default(),
            });
            cores.push(Some(TabId::parse(&tab_id)));
        }
    })
}

/// Pushes whole tab `id` with no root onto the last window, its `focused` and `zoomed`
/// each a `pane_ref` kind plus an index: a saved tab no core holds. An `id` that does not
/// parse, such as the `""` of a query that commits nothing, takes a fresh ID. Sidebar mode,
/// query, toggles and drawer start as nothing to restore. A no-op with no window.
pub fn wolf_ffi_app_state_add_tab(
    id: String,
    directory: String,
    sidebar_visible: bool,
    focused_kind: u8,
    focused_index: u32,
    zoomed_kind: u8,
    zoomed_index: u32,
) {
    guarded(None, (), || {
        let mut scratch = app_scratch();
        let AppScratch { state, cores, .. } = &mut *scratch;
        if let (Some(window), Some(cores)) = (state.windows.last_mut(), cores.last_mut()) {
            cores.push(None);
            window.tabs.push(app::Tab {
                id: TabId::parse(&id).unwrap_or_else(TabId::random),
                directory,
                content: app::TabContent {
                    root: None,
                    focused: pane_ref_from_ffi(focused_kind, focused_index),
                    zoomed: pane_ref_from_ffi(zoomed_kind, zoomed_index),
                    sidebar: app::Sidebar {
                        visible: sidebar_visible,
                        ..app::Sidebar::default()
                    },
                    drawer: None,
                    terminals: None,
                },
            });
        }
    })
}

/// Pushes `tab` onto the last window whole, as the store read it, with a fresh ID when it has
/// none: a saved tab no core holds, such as one read at launch whose core failed to start. Every
/// field it holds is written back, those a front-end does not read included, such as a terminal's
/// number and name. A no-op with no window.
pub fn wolf_ffi_app_state_add_loaded_tab(tab: &FfiAppTab) {
    guarded(None, (), || {
        let mut scratch = app_scratch();
        let AppScratch { state, cores, .. } = &mut *scratch;
        if let (Some(window), Some(cores)) = (state.windows.last_mut(), cores.last_mut()) {
            cores.push(None);
            window.tabs.push(tab.to_tab());
        }
    })
}

/// The last window's last tab in `scratch`, if any.
fn last_tab(scratch: &mut AppScratch) -> Option<&mut app::TabContent> {
    scratch
        .state
        .windows
        .last_mut()
        .and_then(|w| w.tabs.last_mut())
        .map(|t| &mut t.content)
}

/// Sets the last tab's sidebar mode (a `sidebar_mode` discriminant, where
/// `UNSET` or an unknown value maps to `None`), query and three toggles. A no-op
/// with no tab.
pub fn wolf_ffi_app_state_tab_sidebar(
    mode: u8,
    query: String,
    case_sensitive: bool,
    use_regex: bool,
    all_files: bool,
) {
    guarded(None, (), || {
        let mut scratch = app_scratch();
        if let Some(tab) = last_tab(&mut scratch) {
            tab.sidebar.mode = match mode {
                sidebar_mode::TREE => Some(app::SidebarMode::Tree),
                sidebar_mode::SEARCH => Some(app::SidebarMode::Search),
                _ => None,
            };
            tab.sidebar.query = Some(query);
            tab.sidebar.case_sensitive = Some(case_sensitive);
            tab.sidebar.use_regex = Some(use_regex);
            tab.sidebar.all_files = Some(all_files);
        }
    })
}

/// Sets the last tab's drawer. A no-op with no tab.
pub fn wolf_ffi_app_state_tab_drawer(open: bool, share: f64) {
    guarded(None, (), || {
        let mut scratch = app_scratch();
        if let Some(tab) = last_tab(&mut scratch) {
            tab.drawer = Some(app::Drawer { open, share });
        }
    })
}

/// Pushes a pane of `pane_kind` `kind` on `path`, weighing `weight` in its
/// parent, onto the node stack. An unknown kind pushes an empty edit pane, so a
/// later [`wolf_ffi_app_state_push_layout`] count still matches.
pub fn wolf_ffi_app_state_push_pane(kind: u8, path: String, weight: f64) {
    guarded(None, (), || {
        let pane = match kind {
            pane_kind::EDIT => app::Pane::Edit {
                path,
                cursor: None,
                top_line: None,
                in_place: false,
                theme: wolf_core::PreviewTheme::Traditional,
            },
            pane_kind::PREVIEW => app::Pane::Preview {
                path,
                scroll: None,
                theme: wolf_core::PreviewTheme::Traditional,
            },
            pane_kind::TERMINAL => app::Pane::Terminal {
                path,
                number: None,
                name: None,
            },
            _ => empty_edit_pane(),
        };
        app_scratch().stack.push((app::Node::Pane(pane), weight));
    })
}

/// Sets the cursor (`line` 1-based, `col` a 0-based byte column) and the 1-based
/// `top_line` of the node on top of the stack, when it is an edit pane.
pub fn wolf_ffi_app_state_pane_cursor(line: u32, col: u32, top_line: u32) {
    guarded(None, (), || {
        if let Some((
            app::Node::Pane(app::Pane::Edit {
                cursor,
                top_line: top,
                ..
            }),
            _,
        )) = app_scratch().stack.last_mut()
        {
            *cursor = Some(app::Cursor { line, col });
            *top = Some(top_line);
        }
    })
}

/// Sets the scroll of the node on top of the stack, when it is a preview pane.
pub fn wolf_ffi_app_state_pane_scroll(scroll: f64) {
    guarded(None, (), || {
        if let Some((app::Node::Pane(app::Pane::Preview { scroll: s, .. }), _)) =
            app_scratch().stack.last_mut()
        {
            *s = Some(scroll);
        }
    })
}

/// Marks the node on top of the stack as editing in place, when it is an edit pane.
pub fn wolf_ffi_app_state_pane_in_place() {
    guarded(None, (), || {
        if let Some((app::Node::Pane(app::Pane::Edit { in_place, .. }), _)) =
            app_scratch().stack.last_mut()
        {
            *in_place = true;
        }
    })
}

/// Pops the top `child_count` nodes, in push order, into a layout along
/// `orientation` (an `orientation` discriminant) and pushes it back weighing
/// `weight`. A no-op when the stack holds fewer nodes.
pub fn wolf_ffi_app_state_push_layout(orientation: u8, child_count: u32, weight: f64) {
    guarded(None, (), || {
        let mut scratch = app_scratch();
        let count = child_count as usize;
        if scratch.stack.len() < count {
            tracing::warn!(
                "wolf-ffi: app-state push_layout wants {count} children but only {} on the stack",
                scratch.stack.len()
            );
            return;
        }
        let split_at = scratch.stack.len() - count;
        let popped = scratch.stack.split_off(split_at);
        let orientation = match orientation {
            orientation::VERTICAL => app::PaneOrientation::Vertical,
            _ => app::PaneOrientation::Horizontal,
        };
        let weights = popped.iter().map(|(_, w)| *w).collect();
        let children = popped.into_iter().map(|(node, _)| node).collect();
        scratch.stack.push((
            app::Node::Layout(app::Layout {
                orientation,
                weights,
                children,
            }),
            weight,
        ));
    })
}

/// Moves the one remaining node to the last window's last tab's `root`, then
/// clears the stack. A no-op, still clearing it, unless exactly one node remains
/// and a tab exists.
pub fn wolf_ffi_app_state_commit_root() {
    guarded(None, (), || {
        let mut scratch = app_scratch();
        let stack = std::mem::take(&mut scratch.stack);
        let [(node, _)]: [(app::Node, f64); 1] = match stack.try_into() {
            Ok(one) => one,
            Err(stack) => {
                tracing::warn!(
                    "wolf-ffi: app-state commit_root expected 1 root node, found {}",
                    stack.len()
                );
                return;
            }
        };
        if let Some(tab) = last_tab(&mut scratch) {
            tab.root = Some(node);
        }
    })
}

/// Appends tab index `tab` to the last window's recency, which lists the most
/// recently selected tab first. A no-op with no window.
pub fn wolf_ffi_app_state_push_recency(tab: u32) {
    guarded(None, (), || {
        if let Some(recency) = app_scratch().recency.last_mut() {
            recency.push(tab as usize);
        }
    })
}

/// Submits the scratch windows and their recency to the shared app-state store, which joins
/// each core tab with the tab its core posts, and where an unchanged tree writes nothing. A
/// no-op with no state dir.
pub fn wolf_ffi_app_state_commit() {
    guarded(None, (), || {
        let (windows, recency) = app_scratch().entries();
        if let Some(store) = shared_app_state() {
            store.submit(windows, recency);
        }
    })
}

/// Records `window` as the window holding the keyboard in the shared store, `""` (or an ID
/// that does not parse) for none, as `specs/wolf-command.md#3-commands` defines it. Saves
/// nothing. A no-op with no state dir.
pub fn wolf_ffi_app_state_set_focused(window: String) {
    guarded(None, (), || {
        if let Some(store) = shared_app_state() {
            store.set_focused(WindowId::parse(&window));
        }
    })
}

/// The session tab `tab_id` names in the shared store, through [`AppStateStore::tab_session`]:
/// at launch, after [`wolf_ffi_app_state_window_state`], the one its reference was read with.
/// `""` for none, for an ID that does not parse, and with no store.
#[must_use]
pub fn wolf_ffi_app_state_tab_session(tab_id: String) -> String {
    guarded(None, String::new(), || {
        TabId::parse(&tab_id)
            .zip(shared_app_state())
            .and_then(|(id, store)| store.tab_session(id))
            .map(|session| session.to_string())
            .unwrap_or_default()
    })
}

/// The machine of tab `tab_id`'s session in the shared store, through
/// [`AppStateStore::tab_machine`]: at launch, after [`wolf_ffi_app_state_window_state`], the one
/// its reference was read with. `""` for a tab of this machine, for an ID that does not parse,
/// and with no store.
#[must_use]
pub fn wolf_ffi_app_state_tab_machine(tab_id: String) -> String {
    guarded(None, String::new(), || {
        TabId::parse(&tab_id)
            .zip(shared_app_state())
            .and_then(|(id, store)| store.tab_machine(id))
            .unwrap_or_default()
    })
}

/// Makes tab `tab_id` name `session`, a session server's, in the shared store, through
/// [`AppStateStore::serve_tab`]: for a tab whose server writes its own row, such as one that
/// failed to attach at launch. A no-op for an ID that does not parse and with no store.
pub fn wolf_ffi_app_state_serve_tab(tab_id: String, session: String) {
    guarded(None, (), || {
        let ids = TabId::parse(&tab_id).zip(SessionId::parse(&session));
        if let (Some((id, session)), Some(store)) = (ids, shared_app_state()) {
            store.serve_tab(id, session);
        }
    })
}

/// Whether `session` runs inside the app, through [`AppStateStore::runs_inside`] on the shared
/// store. `false` for an ID that does not parse and with no store.
#[must_use]
pub fn wolf_ffi_app_state_runs_inside(session: String) -> bool {
    guarded(None, false, || {
        let store = SessionId::parse(&session).zip(shared_app_state());
        store.is_some_and(|(session, store)| store.runs_inside(session))
    })
}

/// Blocks until the pending app-state write has been attempted, bounded by
/// `STATE_FLUSH_TIMEOUT`. Returns whether it was in time; `true` with no store.
#[must_use]
pub fn wolf_ffi_app_state_flush() -> bool {
    guarded(None, true, || {
        shared_app_state().is_none_or(|store| store.flush(STATE_FLUSH_TIMEOUT))
    })
}

/// The saved window state, for launch, through the shared store. Empty when there
/// is no store, nothing saved, or a `window_state` table from a newer build.
#[must_use]
pub fn wolf_ffi_app_state_window_state() -> FfiAppState {
    guarded(
        None,
        FfiAppState {
            windows: Vec::new(),
        },
        || {
            let state = shared_app_state()
                .and_then(|store| store.window_state())
                .unwrap_or_default();
            FfiAppState {
                windows: state
                    .windows
                    .into_iter()
                    .map(|window| FfiAppWindow { window })
                    .collect(),
            }
        },
    )
}

/// `directory`'s project state, for Open Folder, through
/// [`AppStateStore::project_state`], so a found row is marked used.
#[must_use]
pub fn wolf_ffi_app_state_project_state(directory: String) -> FfiProjectState {
    guarded(None, FfiProjectState::empty(), || {
        let state = shared_app_state().and_then(|store| store.project_state(&directory));
        FfiProjectState { directory, state }
    })
}

/// The tab Open Folder focuses for `directory`: [`app::project_tab`] over the
/// scratch's window state and recency, as fed by the builder minus the commit.
///
/// Reads the scratch only and never opens the store, so a caller outside the
/// store's lifetime (a seam test) can ask it.
#[must_use]
pub fn wolf_ffi_app_state_project_tab(directory: String) -> FfiProjectTab {
    guarded(None, FfiProjectTab { found: None }, || {
        let scratch = app_scratch();
        FfiProjectTab {
            found: app::project_tab(&scratch.state, &scratch.recency, &directory),
        }
    })
}

/// [`wolf_ffi_app_state_project_tab`]'s answer (opaque to Swift): a window index,
/// frontmost first, and a tab index in that window, or nothing.
pub struct FfiProjectTab {
    found: Option<(usize, usize)>,
}

/// `file`'s project directory, by [`wolf_core::project_directory`] over the non-empty
/// directories of every scratch tab, which the front-end feeds as the live tabs' directories.
///
/// Reads the scratch only, like [`wolf_ffi_app_state_project_tab`].
#[must_use]
pub fn wolf_ffi_app_state_project_directory(file: String) -> String {
    guarded(None, String::new(), || {
        let open: Vec<PathBuf> = app_scratch()
            .state
            .windows
            .iter()
            .flat_map(|window| &window.tabs)
            .filter(|tab| !tab.directory.is_empty())
            .map(|tab| PathBuf::from(&tab.directory))
            .collect();
        project_directory(std::path::Path::new(&file), &open)
            .to_string_lossy()
            .into_owned()
    })
}

/// The saved window state (opaque to Swift), vending its windows.
pub struct FfiAppState {
    windows: Vec<FfiAppWindow>,
}

/// One saved window (opaque to Swift, so a `Vec` of it is supported).
#[derive(Clone)]
pub struct FfiAppWindow {
    window: app::Window,
}

/// One saved tab (opaque to Swift). A field with nothing to restore reads
/// `UNSET`, `NONE`, `false`, 0 or `""`.
#[derive(Clone)]
pub struct FfiAppTab {
    id: Option<TabId>,
    directory: String,
    content: app::TabContent,
}

/// One node of a saved tab's tree (opaque to Swift), read recursively through
/// [`FfiAppNode::child`]. A field that does not apply reads 0, `""` or `false`.
pub struct FfiAppNode {
    node: app::Node,
}

/// One directory's project state (opaque to Swift). When [`FfiProjectState::found`]
/// is false every other field reads 0 and the tab is empty.
pub struct FfiProjectState {
    directory: String,
    state: Option<app::ProjectState>,
}

/// Runs `body`, the whole of one bridged function, and returns its value, or `neutral` when it
/// panics.
///
/// Every function `mod ffi` declares, and every hand-written `extern "C"` function, is one call
/// of this: a panic that unwinds out of an `extern "C"` function aborts the process, and with it
/// every tab. `neutral` is what the function returns when it has nothing to give, as for a
/// shut-down core. A caught panic is logged with the call site. When `core` is
/// given, the panic also kills that core as [`WolfCoreHandle::kill`] does and fires its wake, so
/// every later call on it returns its neutral value and [`WolfCoreHandle::liveness`] reads
/// `DEAD`. A handle attached to a session server is detached instead, leaving the session
/// running, and reads [`WolfCoreHandle::connection_lost`], so its tab reconnects.
#[track_caller]
pub fn guarded<T>(core: Option<&WolfCoreHandle>, neutral: T, body: impl FnOnce() -> T) -> T {
    let site = std::panic::Location::caller();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("a panic with no message");
            tracing::error!("wolf-ffi: the bridged call at {site} panicked: {message}");
            if let Some(handle) = core {
                handle.mark_dead();
            }
            neutral
        }
    }
}

// --- Opaque handles ---

/// The core a [`WolfCoreHandle`] drives: in process, or a session server's client.
pub(crate) enum HandleCore {
    /// A [`WolfCore`] in process, which ends with the tab.
    Local(Box<WolfCore>),
    /// A session server's client. `detaches` for a daemon's session, which outlives the tab; not
    /// for a server the client owns, which ends with it.
    Session {
        /// The client.
        client: Box<SessionClient>,
        /// Whether the handle's teardown detaches rather than ends the session.
        detaches: bool,
    },
}

impl Deref for HandleCore {
    type Target = dyn CoreApi;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Local(core) => &**core,
            Self::Session { client, .. } => &**client,
        }
    }
}

impl HandleCore {
    /// Whether the handle's teardown detaches from a session that goes on.
    pub(crate) fn detaches(&self) -> bool {
        matches!(self, Self::Session { detaches: true, .. })
    }

    /// Detaches from the session; an in-process core, which has no session, is shut down.
    pub(crate) fn detach(self) {
        match self {
            Self::Local(core) => {
                if let Err(e) = (*core).shutdown() {
                    tracing::warn!("wolf-ffi: core shutdown failed: {e}");
                }
            }
            Self::Session { client, .. } => (*client).detach(),
        }
    }

    /// Shuts the core down as [`CoreApi::shutdown`] does: an owned server's session ends.
    pub(crate) fn shutdown(self) -> Result<(), wolf_core::CoreError> {
        match self {
            Self::Local(core) => (*core).shutdown(),
            Self::Session { client, .. } => (*client).shutdown(),
        }
    }

    /// Kills the core as [`CoreApi::kill`] does, keeping its swap files.
    pub(crate) fn kill(self) {
        match self {
            Self::Local(core) => (*core).kill(),
            Self::Session { client, .. } => (*client).kill(),
        }
    }
}

/// An opaque, main-thread-only handle to a live core: a [`WolfCore`] in process, or a session
/// server's [`SessionClient`] ([`HandleCore`]).
///
/// [`WolfCore`] is not `Send`; this handle and every method on it are used only on
/// the AppKit main thread. The interior `RefCell<Option<…>>` lets
/// [`shutdown`](WolfCoreHandle::shutdown) take the core out by value (it consumes
/// `self`) while the bridge only ever hands Swift a `&self`. A call that panics has
/// [`guarded`] take the core out and kill it, or detach it from its session, so the handle then
/// reads as shut down.
pub struct WolfCoreHandle {
    core: RefCell<Option<HandleCore>>,
    /// The per-core wake-routing identity token minted by the function that made the handle,
    /// [`wolf_ffi_start`], [`wolf_ffi_start_served`], [`wolf_ffi_attach`] or
    /// [`wolf_ffi_attach_remote`], captured by the core's [`WakeFn`] and carried to the front-end
    /// callback.
    wake_token: u64,
    /// The session attached to by [`wolf_ffi_attach`] or [`wolf_ffi_attach_remote`], `None` for
    /// any other handle.
    session: Option<SessionId>,
    /// That session's directory, as its server answered the hello; `""` for no session.
    session_dir: String,
    /// The machine of that session, by the name given to `ssh`, `None` for this one.
    machine: Option<String>,
    /// Set when a caught panic detached the handle, which reads its connection lost.
    lost: Cell<bool>,
}

impl WolfCoreHandle {
    /// A handle over `core`, whose wakes carry `wake_token`, attached to no session.
    fn new(core: HandleCore, wake_token: u64) -> Self {
        Self {
            core: RefCell::new(Some(core)),
            wake_token,
            session: None,
            session_dir: String::new(),
            machine: None,
            lost: Cell::new(false),
        }
    }
}

/// Starts a core in process. `init_lua` and `cwd` are filesystem paths (mirroring
/// [`CoreConfig`]). Returns `None` (after logging) on any startup error.
///
/// The bridge does not declare it, since no application runs a core in process
/// (`specs/application-state.md#8-one-neovim-per-tab`): wolf-ffi's own tests drive a handle over
/// it, as core's tests drive a [`WolfCore`].
///
/// The terminfo directory comes from `WOLF_TERMINFO_DIR`, which `TabCore.swift` defaults to
/// the bundle's `Contents/Resources/terminfo`; see [`wolf_core::terminfo_dir_from_env`].
///
/// A fresh wake token is minted (via `NEXT_WAKE_TOKEN`) and captured by the
/// core's [`WakeFn`] so wakes route back to THIS tab. The core posts its tab to the shared
/// app-state store once [`WolfCoreHandle::assign_tab_id`] names it, and the coordinator commits
/// the windows naming the tabs through the app-state builder free fns (see
/// [`wolf_ffi_app_state_begin`]).
#[must_use]
pub fn wolf_ffi_start(
    init_lua: String,
    cwd: String,
    cols: u16,
    rows: u16,
) -> Option<WolfCoreHandle> {
    guarded(None, None, || {
        wolf_core::init_tracing();
        let cfg = CoreConfig {
            init_lua: PathBuf::from(init_lua),
            cols,
            rows,
            cwd: PathBuf::from(cwd),
            terminfo_dir: wolf_core::terminfo_dir_from_env(),
        };
        let wake_token = NEXT_WAKE_TOKEN.fetch_add(1, Ordering::Relaxed);
        match WolfCore::start(cfg, registered_wake(wake_token)) {
            Ok(core) => Some(WolfCoreHandle::new(
                HandleCore::Local(Box::new(core)),
                wake_token,
            )),
            Err(e) => {
                tracing::error!("wolf-ffi: WolfCore::start failed: {e}");
                None
            }
        }
    })
}

/// Starts a session server inside the app over a core configured as [`wolf_ffi_start`]
/// configures one, and connects to it. The handle owns the server, so the session ends when the
/// handle shuts down or is killed: an empty tab's, and a folder tab's when the application cannot
/// start a server (`specs/application-state.md#8-one-neovim-per-tab`). It writes no saved state
/// and no socket lists it. `None`, logged, on any startup error.
#[must_use]
pub fn wolf_ffi_start_served(
    init_lua: String,
    cwd: String,
    cols: u16,
    rows: u16,
) -> Option<WolfCoreHandle> {
    guarded(None, None, || {
        wolf_core::init_tracing();
        let cfg = CoreConfig {
            init_lua: PathBuf::from(init_lua),
            cols,
            rows,
            cwd: PathBuf::from(cwd),
            terminfo_dir: wolf_core::terminfo_dir_from_env(),
        };
        let wake_token = NEXT_WAKE_TOKEN.fetch_add(1, Ordering::Relaxed);
        let wake = registered_wake(wake_token);
        match SessionClient::start_in_process(cfg, wake, ClientOptions::default()) {
            Ok(client) => {
                let core = HandleCore::Session {
                    client: Box::new(client),
                    detaches: false,
                };
                Some(WolfCoreHandle::new(core, wake_token))
            }
            Err(e) => {
                tracing::error!("wolf-ffi: a served core did not start: {e}");
                None
            }
        }
    })
}

/// Attaches to the running session `session` under the state directory, showing it in tab
/// `tab_id`, which its hello carries. The handle detaches when it shuts down, is killed or
/// catches a panic, and the session goes on (`specs/application-state.md#9-closing-a-window-and-quitting`).
/// No handle, logged, when `session` does not parse, no server answers on its socket, or the
/// server speaks another protocol version, which [`FfiAttach::other_version`] reads.
#[must_use]
pub fn wolf_ffi_attach(session: String, tab_id: String) -> FfiAttach {
    guarded(None, FfiAttach::panicked(), || {
        wolf_core::init_tracing();
        let Some(id) = SessionId::parse(&session) else {
            return FfiAttach::refused(format!("{session:?} is not a session ID"));
        };
        let Some(state) = wolf_core::state_dir() else {
            return FfiAttach::refused(no_state_error().to_string());
        };
        let host = Host::Local {
            state_dir: &state,
            wolf: None,
        };
        attach_host(host, id, None, &tab_id)
    })
}

/// Attaches to session `session` on `machine`, the name given to `ssh`, through the relay of the
/// process-wide channel to that machine's broker, showing it in tab `tab_id`, as
/// [`wolf_ffi_attach`] attaches to one of this machine. The handle names the machine
/// ([`WolfCoreHandle::machine`]). No handle, logged, when `session` does not parse, the machine or
/// the session cannot be reached, or the server speaks another protocol version.
#[must_use]
pub fn wolf_ffi_attach_remote(machine: String, session: String, tab_id: String) -> FfiAttach {
    guarded(None, FfiAttach::panicked(), || {
        wolf_core::init_tracing();
        let Some(id) = SessionId::parse(&session) else {
            return FfiAttach::refused(format!("{session:?} is not a session ID"));
        };
        let remote = match remote_of(&machine) {
            Ok(remote) => remote,
            Err(e) => return FfiAttach::refused(format!("{machine} cannot be reached: {e}")),
        };
        attach_host(Host::Remote(&remote), id, Some(machine), &tab_id)
    })
}

/// Attaches a client of `session` on `host`, as tab `tab_id`, on `machine` or, for `None`, this
/// machine, and answers its handle, or why there is none.
fn attach_host(
    host: Host<'_>,
    session: SessionId,
    machine: Option<String>,
    tab_id: &str,
) -> FfiAttach {
    let wake_token = NEXT_WAKE_TOKEN.fetch_add(1, Ordering::Relaxed);
    let opts = ClientOptions {
        tab: TabId::parse(tab_id),
        ..ClientOptions::default()
    };
    match host.connect(session, registered_wake(wake_token), opts) {
        Ok(client) => FfiAttach {
            handle: RefCell::new(Some(session_handle(client, wake_token, session, machine))),
            error: String::new(),
            other_version: false,
        },
        Err(e) => {
            tracing::warn!("wolf-ffi: attaching to session {session} failed: {e}");
            FfiAttach {
                handle: RefCell::new(None),
                error: e.to_string(),
                other_version: e.other_version(),
            }
        }
    }
}

/// A handle on `client`, attached to `session` on `machine` or, for `None`, this machine, whose
/// wakes carry `wake_token`. It detaches as [`wolf_ffi_attach`]'s does.
fn session_handle(
    client: SessionClient,
    wake_token: u64,
    session: SessionId,
    machine: Option<String>,
) -> WolfCoreHandle {
    let session_dir = client.hello().dir.clone();
    let core = HandleCore::Session {
        client: Box::new(client),
        detaches: true,
    };
    WolfCoreHandle {
        session: Some(session),
        session_dir,
        machine,
        ..WolfCoreHandle::new(core, wake_token)
    }
}

/// A handle on a client of `session` over `stream`, a connection to its server, as tab `tab_id`,
/// on `machine` or, for `None`, this machine. It detaches as [`wolf_ffi_attach`]'s does. `None`,
/// logged, when the server does not answer the hello or speaks another protocol version.
///
/// The bridge does not declare it: wolf-ffi's tests call it with a stream of their own.
#[must_use]
pub fn attach_stream(
    stream: UnixStream,
    session: SessionId,
    machine: Option<String>,
    tab_id: &str,
) -> Option<WolfCoreHandle> {
    let wake_token = NEXT_WAKE_TOKEN.fetch_add(1, Ordering::Relaxed);
    let opts = ClientOptions {
        tab: TabId::parse(tab_id),
        ..ClientOptions::default()
    };
    match SessionClient::connect(stream, registered_wake(wake_token), opts) {
        Ok(client) => Some(session_handle(client, wake_token, session, machine)),
        Err(e) => {
            tracing::warn!("wolf-ffi: attaching to session {session} failed: {e}");
            None
        }
    }
}

/// What [`wolf_ffi_attach`] or [`wolf_ffi_attach_remote`] answers (opaque to Swift): the handle,
/// or why there is none. Main-thread only, as the handle it holds.
pub struct FfiAttach {
    handle: RefCell<Option<WolfCoreHandle>>,
    error: String,
    other_version: bool,
}

impl FfiAttach {
    /// An attach that failed before it reached a server, for `error`, logged.
    fn refused(error: String) -> Self {
        tracing::warn!("wolf-ffi: cannot attach: {error}");
        Self {
            handle: RefCell::new(None),
            error,
            other_version: false,
        }
    }

    /// The neutral answer of a call that panicked.
    fn panicked() -> Self {
        Self {
            handle: RefCell::new(None),
            error: "the call panicked".to_owned(),
            other_version: false,
        }
    }

    /// The attached handle, which the first call takes; `None` when the attach failed.
    #[must_use]
    pub fn take_handle(&self) -> Option<WolfCoreHandle> {
        guarded(None, None, || self.handle.borrow_mut().take())
    }

    /// Why the attach failed; `""` when it attached.
    #[must_use]
    pub fn error(&self) -> String {
        guarded(None, String::new(), || self.error.clone())
    }

    /// Whether the session's server speaks another protocol version, which
    /// [`wolf_ffi_session_restart`] mends.
    #[must_use]
    pub fn other_version(&self) -> bool {
        guarded(None, false, || self.other_version)
    }
}

/// A session [`wolf_ffi_session_open`] or [`wolf_ffi_session_ensure`] found or started (opaque
/// to Swift).
pub struct FfiSessionTarget {
    session: Option<SessionId>,
    fresh: bool,
    error: String,
}

impl FfiSessionTarget {
    /// The target `result` answers, its error logged as `what`.
    fn from_result(what: &str, result: Result<(SessionId, bool), RegistryError>) -> Self {
        match result {
            Ok((session, fresh)) => Self {
                session: Some(session),
                fresh,
                error: String::new(),
            },
            Err(e) => {
                tracing::warn!("wolf-ffi: {what} failed: {e}");
                Self {
                    session: None,
                    fresh: false,
                    error: e.to_string(),
                }
            }
        }
    }

    /// The neutral target of a call that panicked.
    fn panicked() -> Self {
        Self {
            session: None,
            fresh: false,
            error: "the call panicked".to_owned(),
        }
    }

    /// The session, `""` when none could be opened or started.
    #[must_use]
    pub fn session(&self) -> String {
        guarded(None, String::new(), || {
            self.session.map(|id| id.to_string()).unwrap_or_default()
        })
    }

    /// Whether the session is new, so it restored nothing.
    #[must_use]
    pub fn fresh(&self) -> bool {
        guarded(None, false, || self.fresh)
    }

    /// Why no session could be opened or started; `""` on success.
    #[must_use]
    pub fn error(&self) -> String {
        guarded(None, String::new(), || self.error.clone())
    }
}

/// One session [`wolf_ffi_list_sessions`] lists (opaque to Swift).
pub struct FfiSessionListing {
    listing: SessionListing,
}

impl FfiSessionListing {
    /// The session's ID.
    #[must_use]
    pub fn id(&self) -> String {
        guarded(None, String::new(), || self.listing.id.to_string())
    }

    /// The session's directory.
    #[must_use]
    pub fn dir(&self) -> String {
        guarded(None, String::new(), || self.listing.dir.clone())
    }

    /// Whether a server runs the session; `false` for a saved one.
    #[must_use]
    pub fn running(&self) -> bool {
        guarded(None, false, || self.listing.running)
    }
}

/// A server's answer to [`WolfCoreHandle::end_session`] or [`wolf_ffi_session_restart`] (opaque
/// to Swift), or why none came. The default is not ended, with no reason.
#[derive(Default)]
pub struct FfiEndReply {
    reply: EndReply,
    /// Why no answer came; `""` when the server answered.
    error: String,
}

impl From<EndReply> for FfiEndReply {
    fn from(reply: EndReply) -> Self {
        Self {
            reply,
            error: String::new(),
        }
    }
}

impl FfiEndReply {
    /// The reply of a call that got no answer, for `error`.
    fn failed(error: String) -> Self {
        Self {
            error,
            ..Self::default()
        }
    }
}

/// Ends a handle's session from any thread, from [`WolfCoreHandle::session_ender`] (opaque to
/// Swift). The default, for a handle that is not on a server, answers the default end reply.
#[derive(Default)]
pub struct FfiSessionEnder {
    ender: Option<SessionEnder>,
}

impl FfiSessionEnder {
    /// As [`WolfCoreHandle::end_session`]: ends the session, refusing an unsaved buffer, a
    /// waiting Neovim or a running program unless `force`.
    #[must_use]
    pub fn end_session(&self, force: bool) -> FfiEndReply {
        guarded(None, FfiEndReply::default(), || {
            let Some(ender) = &self.ender else {
                return FfiEndReply::default();
            };
            match ender.end(force) {
                Ok(reply) => FfiEndReply::from(reply),
                Err(e) => {
                    tracing::warn!("wolf-ffi: ending the session got no answer: {e}");
                    FfiEndReply::failed(e.to_string())
                }
            }
        })
    }
}

impl FfiEndReply {
    /// Whether the session ended.
    #[must_use]
    pub fn ended(&self) -> bool {
        guarded(None, false, || self.reply.ended)
    }

    /// Whether an unsaved buffer refused the end.
    #[must_use]
    pub fn unsaved(&self) -> bool {
        guarded(None, false, || self.reply.unsaved)
    }

    /// Whether a Neovim waiting on the user refused the end.
    #[must_use]
    pub fn waiting(&self) -> bool {
        guarded(None, false, || self.reply.waiting)
    }

    /// The running programs that refused the end.
    #[must_use]
    pub fn programs(&self) -> Vec<String> {
        guarded(None, Vec::new(), || self.reply.programs.clone())
    }

    /// Why no answer came; `""` when the server answered.
    #[must_use]
    pub fn error(&self) -> String {
        guarded(None, String::new(), || self.error.clone())
    }
}

/// Ends session `session` on `machine`, the name given to `ssh` or `""` for this machine, and
/// starts it again under its ID with its saved tab, through [`Host::restart`], as for a server of
/// another protocol version (`specs/sessions.md#versions`). On this machine the server starts with
/// the `wolf` binary, `""` for none. Refused as End Session is unless `force`, the refusal
/// answered as the server gave it. Blocks on the end and a start, and needs no core, so call it
/// off the main thread.
#[must_use]
pub fn wolf_ffi_session_restart(
    wolf: String,
    machine: String,
    session: String,
    force: bool,
) -> FfiEndReply {
    guarded(
        None,
        FfiEndReply::failed("the call panicked".to_owned()),
        || {
            let Some(id) = SessionId::parse(&session) else {
                return FfiEndReply::failed(format!("{session:?} is not a session ID"));
            };
            let state;
            let remote;
            let host = if machine.is_empty() {
                let Some(dir) = wolf_core::state_dir() else {
                    return FfiEndReply::failed(no_state_error().to_string());
                };
                state = dir;
                Host::Local {
                    state_dir: &state,
                    wolf: (!wolf.is_empty()).then(|| Path::new(&wolf)),
                }
            } else {
                remote = match remote_of(&machine) {
                    Ok(remote) => remote,
                    Err(e) => {
                        return FfiEndReply::failed(format!("{machine} cannot be reached: {e}"))
                    }
                };
                Host::Remote(&remote)
            };
            match host.restart(id, force) {
                Ok(reply) => FfiEndReply::from(reply),
                Err(e) => {
                    tracing::warn!("wolf-ffi: restarting session {id} failed: {e}");
                    FfiEndReply::failed(e.to_string())
                }
            }
        },
    )
}

/// Open Folder's session for `dir` under the state directory, through
/// [`registry::open_dir`]: the directory's running session, else its saved one started under its
/// ID with the `wolf` binary, else a new one, [`FfiSessionTarget::fresh`]. Blocks while a server
/// starts, and needs no core, so it may run off the main thread.
#[must_use]
pub fn wolf_ffi_session_open(wolf: String, dir: String) -> FfiSessionTarget {
    guarded(None, FfiSessionTarget::panicked(), || {
        let result = wolf_core::state_dir()
            .ok_or_else(no_state)
            .and_then(|state| registry::open_dir(&state, Path::new(&wolf), Path::new(&dir)))
            .map(|opened| (opened.session, opened.fresh));
        FfiSessionTarget::from_result("opening a folder's session", result)
    })
}

/// Starts session `session` in `dir` with the `wolf` binary when no server answers on its
/// socket, through [`registry::ensure`], which restores its saved tab. The target is never
/// fresh. Blocks while a server starts, and needs no core, so it may run off the main thread.
#[must_use]
pub fn wolf_ffi_session_ensure(wolf: String, session: String, dir: String) -> FfiSessionTarget {
    guarded(None, FfiSessionTarget::panicked(), || {
        let result = SessionId::parse(&session)
            .ok_or_else(|| RegistryError::Start(format!("{session:?} is not a session ID")))
            .and_then(|id| {
                let state = wolf_core::state_dir().ok_or_else(no_state)?;
                registry::ensure(&state, Path::new(&wolf), id, Path::new(&dir))?;
                Ok((id, false))
            });
        FfiSessionTarget::from_result("starting a saved session", result)
    })
}

/// Session `session` under the state directory, through [`wolf_core::session::find_session`]:
/// running when its server answers, else saved when a row holds it. `None` for neither, for an
/// ID that does not parse and with no state directory. Needs no core.
#[must_use]
pub fn wolf_ffi_find_session(session: String) -> Option<FfiSessionListing> {
    guarded(None, None, || {
        let id = SessionId::parse(&session)?;
        let listing = find_session(&wolf_core::state_dir()?, id)?;
        Some(FfiSessionListing { listing })
    })
}

/// Whether a server answers on session `session`'s socket, through [`registry::running`].
/// `false` for an ID that does not parse. Needs no core.
#[must_use]
pub fn wolf_ffi_session_running(session: String) -> bool {
    guarded(None, false, || {
        let Some(id) = SessionId::parse(&session) else {
            return false;
        };
        wolf_core::state_dir().is_some_and(|state| registry::running(&state, id))
    })
}

/// The sessions of the state directory, through [`wolf_core::session::list_sessions`]: the
/// running ones, then the saved ones. It identifies each server, waiting up to
/// [`registry::IDENTIFY_TIMEOUT`] for a wedged one, and needs no core, so call it off the main
/// thread.
#[must_use]
pub fn wolf_ffi_list_sessions() -> Vec<FfiSessionListing> {
    guarded(None, Vec::new(), || {
        wolf_core::state_dir().map_or_else(Vec::new, |state| {
            list_sessions(&state)
                .into_iter()
                .map(|listing| FfiSessionListing { listing })
                .collect()
        })
    })
}

/// A broker's answer to [`wolf_ffi_remote_open`], [`wolf_ffi_remote_ensure`] or
/// [`wolf_ffi_remote_running`] (opaque to Swift); its methods are in `remote.rs`. The default
/// is unreached, with no session.
#[derive(Default)]
pub struct FfiRemoteAnswer {
    dir: String,
    session: Option<SessionId>,
    fresh: bool,
    reached: bool,
    running: bool,
    error: String,
}

/// One folder [`wolf_ffi_recent_folders`] lists (opaque to Swift); its methods are in
/// `remote.rs`.
pub struct FfiRecentFolder {
    folder: RecentFolder,
}

/// The `remote-wolf` paths of the configuration [`wolf_ffi_load_config`] last loaded, by machine,
/// which [`REMOTES`] runs. Empty until it loads one.
static REMOTE_WOLF: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// The process-wide channels to other machines, built on first use over
/// [`wolf_core::state_dir`] with [`REMOTE_WOLF`], so every tab of a machine shares its broker's
/// channel. `None` when no state dir resolved.
static REMOTES: OnceLock<Option<Remotes>> = OnceLock::new();

/// The open [`Remote`] of `machine`, through [`REMOTES`].
fn remote_of(machine: &str) -> Result<Arc<Remote>, RemoteError> {
    REMOTES
        .get_or_init(|| {
            let remote_wolf = REMOTE_WOLF
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            wolf_core::state_dir().map(|dir| Remotes::new(dir, remote_wolf))
        })
        .as_ref()
        .ok_or_else(|| RemoteError::Io(no_state_error()))?
        .get(machine)
}

/// Open Remote Folder's session on `machine`, the name given to `ssh`, for the typed `path`:
/// the machine's broker checks that `path` names a directory there, then finds or starts its
/// session as [`wolf_ffi_session_open`] does here. A path that names no directory answers
/// reached, with no session. Waits on `ssh` and the broker, up to a connect's and a request's
/// timeouts, and needs no core, so call it off the main thread once a window shows.
#[must_use]
pub fn wolf_ffi_remote_open(machine: String, path: String) -> FfiRemoteAnswer {
    guarded(None, FfiRemoteAnswer::panicked(), || {
        let answer = remote_of(&machine).and_then(|remote| {
            let Some(dir) = remote.check_dir(&path)? else {
                return Ok(FfiRemoteAnswer {
                    reached: true,
                    error: format!("{path} is not a directory on {machine}"),
                    ..FfiRemoteAnswer::default()
                });
            };
            let opened = remote.open_dir(&dir)?;
            Ok(FfiRemoteAnswer {
                dir,
                session: Some(opened.session),
                fresh: opened.fresh,
                reached: true,
                ..FfiRemoteAnswer::default()
            })
        });
        FfiRemoteAnswer::of_result("opening a remote folder", answer)
    })
}

/// Starts session `session` on `machine` in `dir` when no server runs it there, through its
/// broker's `ensure`, which restores its saved tab. Answers the session on success, never fresh.
/// Waits on `ssh` and the broker, and needs no core, so call it off the main thread once a
/// window shows.
#[must_use]
pub fn wolf_ffi_remote_ensure(machine: String, session: String, dir: String) -> FfiRemoteAnswer {
    guarded(None, FfiRemoteAnswer::panicked(), || {
        let Some(id) = SessionId::parse(&session) else {
            return FfiRemoteAnswer {
                error: format!("{session:?} is not a session ID"),
                ..FfiRemoteAnswer::default()
            };
        };
        let answer = remote_of(&machine)
            .and_then(|remote| remote.ensure(id, &dir))
            .map(|_| FfiRemoteAnswer {
                dir: dir.clone(),
                session: Some(id),
                reached: true,
                ..FfiRemoteAnswer::default()
            });
        FfiRemoteAnswer::of_result("starting a remote session", answer)
    })
}

/// Whether a server runs session `session` on `machine`, through its broker's listing, in
/// [`FfiRemoteAnswer::running`], with the listed session's directory in
/// [`FfiRemoteAnswer::dir`], `""` when the machine lists no such session. Waits on `ssh` and the
/// broker, and needs no core, so call it off the main thread once a window shows.
#[must_use]
pub fn wolf_ffi_remote_running(machine: String, session: String) -> FfiRemoteAnswer {
    guarded(None, FfiRemoteAnswer::panicked(), || {
        let id = SessionId::parse(&session);
        let answer = remote_of(&machine)
            .and_then(|remote| remote.list())
            .map(|sessions| {
                let listed = sessions.into_iter().find(|listing| Some(listing.id) == id);
                let running = listed.as_ref().is_some_and(|row| row.running);
                FfiRemoteAnswer {
                    dir: listed.map(|row| row.dir).unwrap_or_default(),
                    session: id,
                    reached: true,
                    running,
                    ..FfiRemoteAnswer::default()
                }
            });
        FfiRemoteAnswer::of_result("asking for a remote session", answer)
    })
}

/// The process-wide recent-folders store, opened once over [`wolf_core::state_dir`], disabled
/// when none resolved.
static SHARED_RECENT_DIRS: OnceLock<RecentDirs> = OnceLock::new();

/// The process-wide [`RecentDirs`], opening it on first use.
fn shared_recent_dirs() -> &'static RecentDirs {
    SHARED_RECENT_DIRS.get_or_init(|| {
        wolf_core::state_dir().map_or_else(RecentDirs::disabled, |dir| RecentDirs::open(&dir))
    })
}

/// Every machine's recent folders, newest first, as [`RecentDirs::folders`] lists them, for
/// File > Open Recent. Empty with no state dir. Needs no core.
#[must_use]
pub fn wolf_ffi_recent_folders() -> Vec<FfiRecentFolder> {
    guarded(None, Vec::new(), || {
        shared_recent_dirs()
            .folders()
            .into_iter()
            .map(|folder| FfiRecentFolder { folder })
            .collect()
    })
}

/// The error of a session function with no state directory.
fn no_state() -> RegistryError {
    RegistryError::Io(no_state_error())
}

/// The I/O error of a function that needs a state directory and has none.
fn no_state_error() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "no state directory: set WOLF_STATE_DIR or HOME",
    )
}

// --- FfiCell: one resolved grid cell (opaque to Swift) ---

/// One resolved grid cell: its text, foreground/background, and style flags.
///
/// Opaque across the bridge (so a `Vec<FfiCell>` is supported — swift-bridge does
/// not emit Vec support for transparent structs). Colors are held as
/// `Option<Rgb>` (keeping the cell `Clone`); Swift reads them via [`FfiCell::fg`]
/// / [`FfiCell::bg`] / [`FfiCell::special`], which build an [`FfiColor`] on demand.
/// The `text` field is `pub` so the Rust integration test can read `cell.text`
/// directly.
#[derive(Clone)]
pub struct FfiCell {
    /// The displayed text (one grapheme cluster), empty for a wide-char trailing
    /// placeholder or a never-painted cell.
    pub text: String,
    fg: Option<Rgb>,
    bg: Option<Rgb>,
    special: Option<Rgb>,
    flags: u8,
}

// --- FfiGridFrame: one editor grid as a flush published it (opaque to Swift) ---

/// One editor grid as a flush published it, as [`WolfCoreHandle::grid_frame`] reads it, with
/// flat per-row accessors. Shares core's [`GridFrame`] and the [`HighlightTable`] of the snapshot
/// it was read from, so taking it copies no cell, and a held frame resolves as it did when taken.
/// Every accessor answers `0` or empty out of range and on the empty frame.
#[derive(Default)]
pub struct FfiGridFrame {
    frame: Option<Arc<GridFrame>>,
    highlights: HighlightTable,
    cursor: Option<GridCursor>,
}

/// The cursor an [`FfiGridFrame`] holds when it is on the frame's grid, packed as
/// [`FfiGridCursor`] carries it.
#[derive(Clone, Copy, Default)]
struct GridCursor {
    row: u16,
    col: u16,
    shape: u8,
    cell_percentage: u32,
    fill: u32,
    glyph: u32,
}

// --- FfiGridRow: one resolved row of an FfiGridFrame (opaque to Swift) ---

/// One row of an [`FfiGridFrame`] as flat arrays with one entry per column, so a row crosses
/// the bridge in a fixed number of calls rather than an object per cell.
#[derive(Default)]
pub struct FfiGridRow {
    text: String,
    text_ends: Vec<u32>,
    fg: Vec<u32>,
    bg: Vec<u32>,
    special: Vec<u32>,
    flags: Vec<u8>,
}

/// The pane layout core's pane model published (opaque to Swift), read through its columns: a
/// recursive tree cannot cross the bridge as one value, so it crosses in pre-order.
pub struct FfiPaneLayout {
    layout: Arc<wolf_core::PaneLayout>,
}

/// Returns [`wolf_core::MIN_PANE_COLS`], the fewest columns a resize leaves either side of a
/// divider, so the front-end's drag clamp reads core's floor rather than a copy.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_min_pane_cols() -> u16 {
    guarded(None, 0, || wolf_core::MIN_PANE_COLS)
}

/// Returns [`wolf_core::MIN_PANE_ROWS`], the fewest rows a resize leaves either side of a
/// divider, the drawer's included.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_min_pane_rows() -> u16 {
    guarded(None, 0, || wolf_core::MIN_PANE_ROWS)
}

/// Returns [`wolf_core::MARKER_COLUMN_STRIDE`], the column stride of the preview's position
/// markers, so the front-end rounds a cursor column to a marker core emits.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_marker_column_stride() -> u32 {
    guarded(None, 0, || {
        u32::try_from(wolf_core::MARKER_COLUMN_STRIDE).unwrap_or(u32::MAX)
    })
}

/// Returns [`wolf_core::preview::PREVIEW_SCHEME`], the URL scheme the front-end registers its
/// preview asset handler for.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_preview_scheme() -> String {
    guarded(None, String::new(), || {
        wolf_core::preview::PREVIEW_SCHEME.to_owned()
    })
}

/// Returns [`wolf_core::markdown::PREVIEW_PATCH_JS`], the JavaScript of the preview's patch rule,
/// which the front-end's in-place update of a preview pane's page wraps, so the front-end keeps
/// no copy of the rule.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_preview_patch_js() -> String {
    guarded(None, String::new(), || {
        wolf_core::markdown::PREVIEW_PATCH_JS.to_owned()
    })
}

/// Classifies `uri`, a link clicked in a preview of `source_path`, through
/// [`wolf_core::preview::link::classify`]. macOS reports no user gesture, so no
/// [`wolf_core::preview::link::require_gesture`] applies.
///
/// A free FFI fn (no live core required). A panic answers a refusal.
#[must_use]
pub fn wolf_ffi_classify_preview_link(uri: String, source_path: String) -> FfiPreviewLink {
    guarded(None, FfiPreviewLink::refused(), || {
        FfiPreviewLink::from_link(wolf_core::preview::link::classify(&uri, &source_path))
    })
}

/// Returns the custom properties that carry the editor's cells, `font_size` and `cell_height` in
/// points, to a preview page in the theme named `theme`, as
/// [`wolf_core::markdown::editor_cell_properties`] writes them; a name no theme has reads as
/// Traditional ([`wolf_core::PreviewTheme::from_name`]), which reads none.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_editor_cell_properties(theme: String, font_size: f64, cell_height: f64) -> String {
    guarded(None, String::new(), || {
        let theme = wolf_core::PreviewTheme::from_name(&theme);
        wolf_core::markdown::editor_cell_properties(theme, font_size, cell_height)
    })
}

/// Returns the zoom a page in the theme named `theme` is drawn at for its tab's font scale
/// `scale`, as [`wolf_core::markdown::page_zoom`] answers it; a name no theme has reads as
/// Traditional ([`wolf_core::PreviewTheme::from_name`]).
///
/// A free FFI fn (no live core required). A panic answers 1, the zoom of a scale of 1.
#[must_use]
pub fn wolf_ffi_page_zoom(theme: String, scale: f64) -> f64 {
    guarded(None, 1.0, || {
        wolf_core::markdown::page_zoom(wolf_core::PreviewTheme::from_name(&theme), scale)
    })
}

/// The stylesheet fixtures of wolf-core's `tests/testdata/stylesheet/`, each by its file stem,
/// which [`wolf_ffi_dom_fixture`] and [`wolf_ffi_dom_check`] serve.
const DOM_FIXTURES: [(&str, &str); 21] = [
    (
        "authored-attribute",
        include_str!("../../wolf-core/tests/testdata/stylesheet/authored-attribute.markdown"),
    ),
    (
        "authored-comments",
        include_str!("../../wolf-core/tests/testdata/stylesheet/authored-comments.markdown"),
    ),
    (
        "authored-span",
        include_str!("../../wolf-core/tests/testdata/stylesheet/authored-span.markdown"),
    ),
    (
        "headings",
        include_str!("../../wolf-core/tests/testdata/stylesheet/headings.markdown"),
    ),
    (
        "paragraphs",
        include_str!("../../wolf-core/tests/testdata/stylesheet/paragraphs.markdown"),
    ),
    (
        "scenes",
        include_str!("../../wolf-core/tests/testdata/stylesheet/scenes.markdown"),
    ),
    (
        "inline-code",
        include_str!("../../wolf-core/tests/testdata/stylesheet/inline-code.markdown"),
    ),
    (
        "borders",
        include_str!("../../wolf-core/tests/testdata/stylesheet/borders.markdown"),
    ),
    (
        "faces",
        include_str!("../../wolf-core/tests/testdata/stylesheet/faces.markdown"),
    ),
    (
        "colours",
        include_str!("../../wolf-core/tests/testdata/stylesheet/colours.markdown"),
    ),
    (
        "modern",
        include_str!("../../wolf-core/tests/testdata/stylesheet/modern.markdown"),
    ),
    (
        "manuscript",
        include_str!("../../wolf-core/tests/testdata/stylesheet/manuscript.markdown"),
    ),
    (
        "links",
        include_str!("../../wolf-core/tests/testdata/stylesheet/links.markdown"),
    ),
    (
        "links-modern",
        include_str!("../../wolf-core/tests/testdata/stylesheet/links-modern.markdown"),
    ),
    (
        "links-manuscript",
        include_str!("../../wolf-core/tests/testdata/stylesheet/links-manuscript.markdown"),
    ),
    (
        "superscripts",
        include_str!("../../wolf-core/tests/testdata/stylesheet/superscripts.markdown"),
    ),
    (
        "superscripts-modern",
        include_str!("../../wolf-core/tests/testdata/stylesheet/superscripts-modern.markdown"),
    ),
    (
        "superscripts-manuscript",
        include_str!("../../wolf-core/tests/testdata/stylesheet/superscripts-manuscript.markdown"),
    ),
    (
        "footnotes",
        include_str!("../../wolf-core/tests/testdata/stylesheet/footnotes.markdown"),
    ),
    (
        "footnotes-modern",
        include_str!("../../wolf-core/tests/testdata/stylesheet/footnotes-modern.markdown"),
    ),
    (
        "footnotes-manuscript",
        include_str!("../../wolf-core/tests/testdata/stylesheet/footnotes-manuscript.markdown"),
    ),
];

/// What [`wolf_ffi_dom_check`] answers when the check panics: a line, so that a panic never
/// reads as the empty answer that passes.
const DOM_CHECK_PANICKED: &str = "the stylesheet check panicked, so it judged nothing";

/// Returns [`wolf_core::markdown::dom_metrics::MEASURE_SCRIPT`], which a stylesheet test runs in
/// a loaded preview page as the body of an async function.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_dom_measure_script() -> String {
    guarded(None, String::new(), || {
        wolf_core::markdown::dom_metrics::MEASURE_SCRIPT.to_owned()
    })
}

/// Returns the file stem of each stylesheet fixture [`wolf_ffi_dom_fixture`] serves, in the
/// order the bridge holds them, so that a stylesheet test runs every fixture without a list of
/// its own.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_dom_fixture_names() -> Vec<String> {
    guarded(None, Vec::new(), || {
        DOM_FIXTURES
            .iter()
            .map(|&(stem, _)| stem.to_owned())
            .collect()
    })
}

/// Returns the text of the stylesheet fixture `name`, a file stem of wolf-core's
/// `tests/testdata/stylesheet/`, or the empty string when no fixture has that name.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_dom_fixture(name: String) -> String {
    guarded(None, String::new(), || {
        dom_fixture(&name).unwrap_or_default().to_owned()
    })
}

/// Returns the text of the `<style>` element in the head of the theme that the stylesheet fixture
/// `name` names, `name` taken as [`wolf_ffi_dom_fixture`] takes it, or the empty string when no
/// fixture has that name or it does not parse.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests read to put a
/// fixture's theme into a page the app loaded; the app does not call it.
#[must_use]
pub fn wolf_ffi_dom_fixture_style(name: String) -> String {
    guarded(None, String::new(), || {
        let parsed = dom_fixture(&name).map(wolf_core::markdown::dom_metrics::Fixture::parse);
        let Some(Ok(fixture)) = parsed else {
            return String::new();
        };
        let theme = fixture.theme();
        let head = wolf_core::markdown::preview_head(theme);
        head.split_once("<style>")
            .and_then(|(_, rest)| rest.rsplit_once("</style>"))
            .map_or_else(String::new, |(style, _)| style.to_owned())
    })
}

/// Judges `metrics`, the JSON that [`wolf_core::markdown::dom_metrics::MEASURE_SCRIPT`] returned
/// in a loaded preview page, against the stylesheet fixture `fixture`, a file stem as
/// [`wolf_ffi_dom_fixture`] takes it, through [`wolf_core::markdown::dom_metrics::check`]. It
/// answers one line per violation, the violation's `Display`.
///
/// An unknown fixture, a fixture that does not parse, metrics `check` cannot judge and a panic
/// each answer one line saying so, so only the empty answer is a pass.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests call; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_dom_check(fixture: String, metrics: String) -> Vec<String> {
    guarded(None, vec![DOM_CHECK_PANICKED.to_owned()], || {
        let Some(text) = dom_fixture(&fixture) else {
            return vec![format!("no stylesheet fixture is named {fixture:?}")];
        };
        let parsed = match wolf_core::markdown::dom_metrics::Fixture::parse(text) {
            Ok(parsed) => parsed,
            Err(e) => return vec![format!("fixture {fixture:?} does not parse: {e}")],
        };
        match wolf_core::markdown::dom_metrics::check(&parsed, &metrics) {
            Ok(violations) => violations.iter().map(ToString::to_string).collect(),
            Err(e) => vec![format!("the check could not judge the metrics: {e}")],
        }
    })
}

/// What [`wolf_ffi_swap_check`] answers when the check panics: a line, so that a panic never
/// reads as the empty answer that passes.
const SWAP_CHECK_PANICKED: &str = "the swap check panicked, so it judged nothing";

/// Returns [`wolf_core::markdown::swap_metrics::script`], which a stylesheet test runs in a loaded
/// preview page as the body of an async function.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_swap_script() -> String {
    guarded(None, String::new(), || {
        wolf_core::markdown::swap_metrics::script()
    })
}

/// Judges `reading`, the JSON that [`wolf_ffi_swap_script`]'s script returned in a loaded preview
/// page, through [`wolf_core::markdown::swap_metrics::check`]: no line when the check passes it,
/// and the one line the check fails it with when it does not, so only the empty answer is a pass.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests call; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_swap_check(reading: String) -> Vec<String> {
    guarded(None, vec![SWAP_CHECK_PANICKED.to_owned()], || {
        wolf_core::markdown::swap_metrics::check(&reading)
            .err()
            .into_iter()
            .collect()
    })
}

/// The text of the stylesheet fixture `name` in [`DOM_FIXTURES`], if any.
fn dom_fixture(name: &str) -> Option<&'static str> {
    DOM_FIXTURES
        .iter()
        .find(|&&(fixture, _)| fixture == name)
        .map(|&(_, text)| text)
}

/// The active-range fixtures of wolf-core's `tests/testdata/active-range/`, each by its file
/// stem, which [`wolf_ffi_active_range_fixture`], [`wolf_ffi_active_range_scenario`] and
/// [`wolf_ffi_active_range_check`] serve.
const ACTIVE_RANGE_FIXTURES: &[(&str, &str)] = &[
    (
        "authored-attribute",
        include_str!("../../wolf-core/tests/testdata/active-range/authored-attribute.markdown"),
    ),
    (
        "authored-comments",
        include_str!("../../wolf-core/tests/testdata/active-range/authored-comments.markdown"),
    ),
    (
        "authored-frameset",
        include_str!("../../wolf-core/tests/testdata/active-range/authored-frameset.markdown"),
    ),
    (
        "authored-marker",
        include_str!("../../wolf-core/tests/testdata/active-range/authored-marker.markdown"),
    ),
    (
        "authored-part",
        include_str!("../../wolf-core/tests/testdata/active-range/authored-part.markdown"),
    ),
    (
        "authored-span",
        include_str!("../../wolf-core/tests/testdata/active-range/authored-span.markdown"),
    ),
    (
        "cell",
        include_str!("../../wolf-core/tests/testdata/active-range/cell.markdown"),
    ),
    (
        "click",
        include_str!("../../wolf-core/tests/testdata/active-range/click.markdown"),
    ),
    (
        "commands",
        include_str!("../../wolf-core/tests/testdata/active-range/commands.markdown"),
    ),
    (
        "containers",
        include_str!("../../wolf-core/tests/testdata/active-range/containers.markdown"),
    ),
    (
        "footnotes",
        include_str!("../../wolf-core/tests/testdata/active-range/footnotes.markdown"),
    ),
    (
        "geometry",
        include_str!("../../wolf-core/tests/testdata/active-range/geometry.markdown"),
    ),
    (
        "held",
        include_str!("../../wolf-core/tests/testdata/active-range/held.markdown"),
    ),
    (
        "kinds",
        include_str!("../../wolf-core/tests/testdata/active-range/kinds.markdown"),
    ),
    (
        "long-part",
        include_str!("../../wolf-core/tests/testdata/active-range/long-part.markdown"),
    ),
    (
        "marks",
        include_str!("../../wolf-core/tests/testdata/active-range/marks.markdown"),
    ),
    (
        "paint",
        include_str!("../../wolf-core/tests/testdata/active-range/paint.markdown"),
    ),
    (
        "raw-text",
        include_str!("../../wolf-core/tests/testdata/active-range/raw-text.markdown"),
    ),
    (
        "rows",
        include_str!("../../wolf-core/tests/testdata/active-range/rows.markdown"),
    ),
    (
        "scrolling",
        include_str!("../../wolf-core/tests/testdata/active-range/scrolling.markdown"),
    ),
    (
        "search",
        include_str!("../../wolf-core/tests/testdata/active-range/search.markdown"),
    ),
    (
        "slice",
        include_str!("../../wolf-core/tests/testdata/active-range/slice.markdown"),
    ),
    (
        "strip",
        include_str!("../../wolf-core/tests/testdata/active-range/strip.markdown"),
    ),
    (
        "swap",
        include_str!("../../wolf-core/tests/testdata/active-range/swap.markdown"),
    ),
    (
        "tall",
        include_str!("../../wolf-core/tests/testdata/active-range/tall.markdown"),
    ),
    (
        "unbalanced",
        include_str!("../../wolf-core/tests/testdata/active-range/unbalanced.markdown"),
    ),
    (
        "whole",
        include_str!("../../wolf-core/tests/testdata/active-range/whole.markdown"),
    ),
];

/// What [`wolf_ffi_active_range_check`] answers when the check panics: a line, so that a panic
/// never reads as the empty answer that passes.
const ACTIVE_RANGE_CHECK_PANICKED: &str = "the active-range check panicked, so it judged nothing";

/// Returns [`wolf_core::markdown::active_range::ACTIVE_RANGE_SCRIPT`], the active range's page
/// logic, which a front-end evaluates in a preview page.
///
/// A free FFI fn (no live core required), which the macOS DOM tests read.
#[must_use]
pub fn wolf_ffi_active_range_script() -> String {
    guarded(None, String::new(), || {
        wolf_core::markdown::active_range::ACTIVE_RANGE_SCRIPT.to_owned()
    })
}

/// Returns the file stem of each active-range fixture [`wolf_ffi_active_range_fixture`] serves,
/// in the order the bridge holds them, so that a test runs every fixture without a list of its
/// own.
///
/// A free FFI fn (no live core required), which the macOS active-range tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_active_range_fixture_names() -> Vec<String> {
    guarded(None, Vec::new(), || {
        ACTIVE_RANGE_FIXTURES
            .iter()
            .map(|&(stem, _)| stem.to_owned())
            .collect()
    })
}

/// Returns the text of the active-range fixture `name`, a file stem of wolf-core's
/// `tests/testdata/active-range/`, or the empty string when no fixture has that name.
///
/// A free FFI fn (no live core required), which the macOS active-range tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_active_range_fixture(name: String) -> String {
    guarded(None, String::new(), || {
        active_range_fixture(&name).unwrap_or_default().to_owned()
    })
}

/// Returns the scenario script of the active-range fixture `name`, as
/// [`wolf_core::markdown::active_range_metrics::Fixture::scenario_script`] composes it, or the
/// empty string when no fixture has that name or the fixture does not parse.
///
/// A free FFI fn (no live core required), which the macOS active-range tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_active_range_scenario(name: String) -> String {
    guarded(None, String::new(), || {
        active_range_fixture(&name)
            .and_then(|text| wolf_core::markdown::active_range_metrics::Fixture::parse(text).ok())
            .map(|fixture| fixture.scenario_script())
            .unwrap_or_default()
    })
}

/// Judges `readings`, the JSON that the scenario of the active-range fixture `fixture` returned
/// in a loaded preview page, through [`wolf_core::markdown::active_range_metrics::check`]. It
/// answers one line per violation, the violation's `Display`.
///
/// An unknown fixture, a fixture that does not parse, readings `check` cannot judge and a panic
/// each answer one line saying so, so only the empty answer is a pass.
///
/// A free FFI fn (no live core required), which the macOS active-range tests call; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_active_range_check(fixture: String, readings: String) -> Vec<String> {
    guarded(None, vec![ACTIVE_RANGE_CHECK_PANICKED.to_owned()], || {
        let Some(text) = active_range_fixture(&fixture) else {
            return vec![format!("no active-range fixture is named {fixture:?}")];
        };
        let parsed = match wolf_core::markdown::active_range_metrics::Fixture::parse(text) {
            Ok(parsed) => parsed,
            Err(e) => return vec![format!("fixture {fixture:?} does not parse: {e}")],
        };
        match wolf_core::markdown::active_range_metrics::check(&parsed, &readings) {
            Ok(violations) => violations.iter().map(ToString::to_string).collect(),
            Err(e) => vec![format!("the check could not judge the readings: {e}")],
        }
    })
}

/// The text of the active-range fixture `name` in [`ACTIVE_RANGE_FIXTURES`], if any.
fn active_range_fixture(name: &str) -> Option<&'static str> {
    ACTIVE_RANGE_FIXTURES
        .iter()
        .find(|&&(fixture, _)| fixture == name)
        .map(|&(_, text)| text)
}

/// The parts fixtures of wolf-core's `tests/testdata/parts/`, each by its file stem, which the
/// tree check of [`wolf_ffi_parts_script`] reads with the stylesheet and active-range fixtures.
const PART_FIXTURES: [(&str, &str); 17] = [
    (
        "b-left-open-inline",
        include_str!("../../wolf-core/tests/testdata/parts/b-left-open-inline.markdown"),
    ),
    (
        "br-inline",
        include_str!("../../wolf-core/tests/testdata/parts/br-inline.markdown"),
    ),
    (
        "comment-only",
        include_str!("../../wolf-core/tests/testdata/parts/comment-only.markdown"),
    ),
    (
        "details-over-blocks",
        include_str!("../../wolf-core/tests/testdata/parts/details-over-blocks.markdown"),
    ),
    (
        "div-end-alone",
        include_str!("../../wolf-core/tests/testdata/parts/div-end-alone.markdown"),
    ),
    (
        "div-in-one-block",
        include_str!("../../wolf-core/tests/testdata/parts/div-in-one-block.markdown"),
    ),
    (
        "div-inline",
        include_str!("../../wolf-core/tests/testdata/parts/div-inline.markdown"),
    ),
    (
        "div-left-open",
        include_str!("../../wolf-core/tests/testdata/parts/div-left-open.markdown"),
    ),
    (
        "div-left-open-inline",
        include_str!("../../wolf-core/tests/testdata/parts/div-left-open-inline.markdown"),
    ),
    (
        "no-raw-markup",
        include_str!("../../wolf-core/tests/testdata/parts/no-raw-markup.markdown"),
    ),
    (
        "part-end-tag",
        include_str!("../../wolf-core/tests/testdata/parts/part-end-tag.markdown"),
    ),
    (
        "part-start-tag",
        include_str!("../../wolf-core/tests/testdata/parts/part-start-tag.markdown"),
    ),
    (
        "span-inline",
        include_str!("../../wolf-core/tests/testdata/parts/span-inline.markdown"),
    ),
    (
        "span-left-open",
        include_str!("../../wolf-core/tests/testdata/parts/span-left-open.markdown"),
    ),
    (
        "style-left-open",
        include_str!("../../wolf-core/tests/testdata/parts/style-left-open.markdown"),
    ),
    (
        "sup-inline",
        include_str!("../../wolf-core/tests/testdata/parts/sup-inline.markdown"),
    ),
    (
        "table-cell-left-open",
        include_str!("../../wolf-core/tests/testdata/parts/table-cell-left-open.markdown"),
    ),
];

/// What [`wolf_ffi_parts_check`] answers when the check panics: a line, so that a panic never
/// reads as the empty answer that passes.
const PARTS_CHECK_PANICKED: &str = "the parts check panicked, so it judged nothing";

/// Every fixture the tree check reads, as `dir/stem` beside its text, sorted by that name: the
/// stylesheet, active-range and parts fixtures of wolf-core's `tests/testdata/`.
fn tree_sources() -> Vec<(String, &'static str)> {
    let mut sources: Vec<(String, &'static str)> = [
        ("stylesheet", &DOM_FIXTURES[..]),
        ("active-range", ACTIVE_RANGE_FIXTURES),
        ("parts", &PART_FIXTURES[..]),
    ]
    .into_iter()
    .flat_map(|(dir, fixtures)| {
        fixtures
            .iter()
            .map(move |&(stem, text)| (format!("{dir}/{stem}"), text))
    })
    .collect();
    sources.sort();
    sources
}

/// Returns the script of the parts check `check` of
/// [`wolf_core::markdown::part_metrics`], which a stylesheet test runs in a loaded preview page
/// as the body of an async function: [`wolf_core::markdown::part_metrics::tree_script`] over
/// every fixture [`tree_sources`] gives for `tree`, and
/// [`wolf_core::markdown::part_metrics::layout_script`] or
/// [`wolf_core::markdown::part_metrics::cost_script`] for `layout` or `cost`. It returns the
/// empty string for another name.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_parts_script(check: String) -> String {
    guarded(None, String::new(), || {
        use wolf_core::markdown::part_metrics;
        match check.as_str() {
            "tree" => {
                let sources = tree_sources();
                let named: Vec<(&str, &str)> = sources
                    .iter()
                    .map(|(name, text)| (name.as_str(), *text))
                    .collect();
                part_metrics::tree_script(&named)
            }
            "layout" => part_metrics::layout_script(),
            "cost" => part_metrics::cost_script(),
            _ => String::new(),
        }
    })
}

/// Judges `reading`, the JSON that the script of [`wolf_ffi_parts_script`] for `check` returned
/// in a loaded preview page, through that check of [`wolf_core::markdown::part_metrics`]: no line
/// when it passes the reading, the one line it fails it with when it does not, and a line for a
/// name that is no check's, so only the empty answer is a pass.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests call; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_parts_check(check: String, reading: String) -> Vec<String> {
    guarded(None, vec![PARTS_CHECK_PANICKED.to_owned()], || {
        use wolf_core::markdown::part_metrics;
        let judged = match check.as_str() {
            "tree" => part_metrics::tree_check(&reading),
            "layout" => part_metrics::layout_check(&reading),
            "cost" => part_metrics::cost_check(&reading),
            _ => Err(format!("no parts check is named {check:?}")),
        };
        judged.err().into_iter().collect()
    })
}

/// What [`wolf_ffi_calls_check`] answers when the check panics: a line, so that a panic never
/// reads as the empty answer that passes.
const CALLS_CHECK_PANICKED: &str = "the call check panicked, so it judged nothing";

/// Returns the script of the call check `check` of [`wolf_core::markdown::call_metrics`], which a
/// stylesheet test runs in a loaded preview page as the body of an async function:
/// [`wolf_core::markdown::call_metrics::cost_script`] for `cost` and
/// [`wolf_core::markdown::call_metrics::swap_script`] for `swap`, or of a check of
/// [`wolf_core::markdown::patch_metrics`]: [`wolf_core::markdown::patch_metrics::cost_script`]
/// for `patch-cost` and [`wolf_core::markdown::patch_metrics::script`] of `group` for
/// `patch-<group>`. It returns the empty string for another name.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests read; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_calls_script(check: String) -> String {
    guarded(None, String::new(), || {
        use wolf_core::markdown::{call_metrics, patch_metrics};
        match check.as_str() {
            "cost" => call_metrics::cost_script(),
            "swap" => call_metrics::swap_script(),
            "patch-cost" => patch_metrics::cost_script().unwrap_or_default(),
            other => other
                .strip_prefix("patch-")
                .and_then(patch_metrics::script)
                .unwrap_or_default(),
        }
    })
}

/// Judges `reading`, the JSON that the script of [`wolf_ffi_calls_script`] for `check` returned
/// in a loaded preview page, through that check of [`wolf_core::markdown::call_metrics`] or
/// [`wolf_core::markdown::patch_metrics`]: no line when it passes the reading, the one line it
/// fails it with when it does not, and a line for a name that is no check's, so only the empty
/// answer is a pass.
///
/// A free FFI fn (no live core required), which the macOS stylesheet tests call; the app does
/// not call it.
#[must_use]
pub fn wolf_ffi_calls_check(check: String, reading: String) -> Vec<String> {
    guarded(None, vec![CALLS_CHECK_PANICKED.to_owned()], || {
        use wolf_core::markdown::{call_metrics, patch_metrics};
        let judged = match check.as_str() {
            "cost" => call_metrics::cost_check(&reading),
            "swap" => call_metrics::swap_check(&reading),
            "patch-cost" => patch_metrics::cost_check(&reading),
            other => match other.strip_prefix("patch-") {
                Some(group) => patch_metrics::check(group, &reading),
                None => Err(format!("no call check is named {check:?}")),
            },
        };
        judged.err().into_iter().collect()
    })
}

/// Returns the page core composes for the Markdown `source` under the root style `root_style`,
/// in the theme whose [`wolf_core::PreviewTheme::name`] is `theme`:
/// [`wolf_core::markdown::preview_page`] around [`wolf_core::markdown::render_body`] of `source`,
/// with every code block plain. Answers the empty string for a name no theme has.
///
/// A free FFI fn (no live core required), which the macOS program of `tools/webview-probe.sh`
/// loads; the app does not call it.
#[must_use]
pub fn wolf_ffi_markdown_page(source: String, root_style: String, theme: String) -> String {
    guarded(None, String::new(), || {
        let Some(theme) = wolf_core::PreviewTheme::ALL
            .into_iter()
            .find(|t| t.name() == theme)
        else {
            return String::new();
        };
        wolf_core::markdown::preview_page(
            theme,
            &wolf_core::markdown::render_body(&source, &[]),
            &root_style,
        )
    })
}

/// Returns [`wolf_core::FIRST_SHAPED_CHAR`], below which [`wolf_ffi_cell_shapes`] draws nothing,
/// so the front-end skips the crossing for every lower code point.
///
/// A free FFI fn (no live core required).
#[must_use]
pub fn wolf_ffi_cell_shapes_first() -> u32 {
    guarded(None, 0, || u32::from(wolf_core::FIRST_SHAPED_CHAR))
}

/// The primitives [`wolf_core::cell_shapes()`] draws `code_point` with in a cell `width` ×
/// `height` device pixels with the font's `underline_thickness`, one column per kind.
///
/// A free FFI fn (no live core required). An invalid code point, or a panic, answers "not drawn".
#[must_use]
pub fn wolf_ffi_cell_shapes(
    code_point: u32,
    width: f64,
    height: f64,
    underline_thickness: f64,
) -> FfiCellShapes {
    guarded(None, FfiCellShapes::default(), || {
        let shapes = char::from_u32(code_point).and_then(|ch| {
            wolf_core::cell_shapes(
                ch,
                wolf_core::ShapeMetrics {
                    width,
                    height,
                    underline_thickness,
                },
            )
        });
        FfiCellShapes::from_shapes(shapes)
    })
}

// --- FfiLayoutIntent: a drained layout intent (opaque to Swift) ---

/// One drained layout intent (opaque to Swift, so a `Vec<FfiLayoutIntent>` is
/// supported — swift-bridge emits Vec support only for opaque types).
///
/// Flattens [`wolf_core::LayoutIntent`]'s variants into a tagged struct: `kind`
/// discriminates (`intent_kind::SPLIT` / `FOCUS_DIR` / `DRAWER_OPEN`); a SPLIT
/// carries `orientation` + `from` + `win`; a FOCUS_DIR carries `dir` + `from`; a
/// DRAWER_OPEN carries just `win` (the unused scalar fields are 0).
pub struct FfiLayoutIntent {
    kind: u8,
    orientation: u8,
    dir: u8,
    from: i64,
    win: i64,
}

// --- FfiCommand: one drained user-triggered command (opaque to Swift) ---

/// One drained command (opaque to Swift, so a `Vec<FfiCommand>` is supported —
/// swift-bridge emits Vec support only for opaque types).
///
/// Carries just the `command_kind` discriminant of a [`wolf_core::Command`];
/// the front-end maps it to a native action.
pub struct FfiCommand {
    kind: u8,
}

/// Returns one past the highest `command_kind` value, whether a command holds it or it is
/// retired, so every [`FfiCommand::kind`] and every retired value is below it.
///
/// A free FFI fn (no live core required). Swift reads it to check that `CommandKind`
/// decodes every command core can drain, no retired value, and nothing past them.
///
/// When the values outgrow a `u8`, which the `command_kind` discriminants could not carry
/// either, the panic is caught by [`guarded`] and this returns `0`, its neutral value.
#[must_use]
pub fn wolf_ffi_command_kind_end() -> u8 {
    guarded(None, 0, || {
        let held = command_kind::ALL.iter().map(|&(_, value)| value);
        let retired = command_kind::RETIRED.iter().map(|&value| u32::from(value));
        let highest = held.chain(retired).max().unwrap_or_default();
        u8::try_from(highest + 1).expect("command_kind outgrew a u8 discriminant")
    })
}

/// Returns whether `kind` is a retired `command_kind` value: one no command holds, never
/// reused, which Swift decodes as it decodes any value no command holds.
///
/// A free FFI fn (no live core required), which Swift's and Rust's command tests read; the
/// app does not call it.
#[must_use]
pub fn wolf_ffi_command_kind_retired(kind: u8) -> bool {
    guarded(None, false, || command_kind::RETIRED.contains(&kind))
}

/// Returns the [`FfiCommand::kind`] that the command with registry id `id` drains as,
/// or `u8::MAX` when no registered command has that id.
///
/// A free FFI fn (no live core required), so a test can read Rust's discriminant for
/// an id without starting Neovim.
#[must_use]
pub fn wolf_ffi_command_kind(id: String) -> u8 {
    guarded(None, u8::MAX, || {
        Command::from_id(&id).map_or(u8::MAX, |command| FfiCommand::from_command(command).kind())
    })
}

/// Returns the name of every discriminant module of [`DISCRIMINANT_TABLES`], in declaration
/// order.
///
/// A free FFI fn (no live core required), which `BridgeDiscriminantTests` reads to find every
/// module Swift must mirror; the app does not call it.
#[must_use]
pub fn wolf_ffi_discriminant_tables() -> Vec<String> {
    guarded(None, Vec::new(), || {
        DISCRIMINANT_TABLES
            .iter()
            .map(|&(table, _)| table.to_owned())
            .collect()
    })
}

/// Returns the names of the constants of the discriminant module named `table`, in declaration
/// order, or none when no module has that name.
///
/// A free FFI fn (no live core required), which `BridgeDiscriminantTests` compares with the
/// cases of the module's Swift mirror; the app does not call it.
#[must_use]
pub fn wolf_ffi_discriminant_names(table: String) -> Vec<String> {
    guarded(None, Vec::new(), || {
        discriminant_constants(&table)
            .iter()
            .map(|&(name, _)| name.to_owned())
            .collect()
    })
}

/// Returns the value of constant `name` of the discriminant module named `table`, or
/// `u32::MAX` when that module has no constant by that name or no module has that name.
///
/// A free FFI fn (no live core required), which `BridgeDiscriminantTests` reads to compare each
/// Swift case's raw value with its constant; the app does not call it.
#[must_use]
pub fn wolf_ffi_discriminant(table: String, name: String) -> u32 {
    guarded(None, u32::MAX, || {
        discriminant_constants(&table)
            .iter()
            .find(|&&(constant, _)| constant == name)
            .map_or(u32::MAX, |&(_, value)| value)
    })
}

/// The constants of the discriminant module named `table`, empty when no module has that name.
fn discriminant_constants(table: &str) -> &'static [(&'static str, u32)] {
    DISCRIMINANT_TABLES
        .iter()
        .find(|&&(name, _)| name == table)
        .map(|&(_, constants)| constants)
        .unwrap_or_default()
}

// --- FfiCommandPalette / FfiCommandRow: the command-palette session (opaque to Swift) ---

/// A command-palette session (opaque to Swift).
///
/// Assembled at [`WolfCoreHandle::command_palette`] from every machine's recent
/// folders + the global command MRU; the front-end appends each OTHER open window via
/// [`add_window`](Self::add_window) and filters per keystroke via
/// [`ranked`](Self::ranked). Like [`WolfCoreHandle`] this is a MAIN-THREAD-ONLY
/// handle: the `RefCell<Vec<PaletteWindow>>` gives interior mutability for
/// `add_window` behind the bridge's `&self`, and is only ever touched on the
/// AppKit main thread.
pub struct FfiCommandPalette {
    /// Every machine's recent folders at construction, as [`wolf_ffi_recent_folders`]
    /// lists them (the "Open Recent Folder" candidate source).
    recent_dirs: Vec<RecentFolder>,
    /// The OTHER open windows the front-end has appended (the "Switch to Window"
    /// candidate source).
    windows: RefCell<Vec<PaletteWindow>>,
    /// The global command MRU (read for MRU-first ranking; written by
    /// [`record`](Self::record)).
    command_mru: CommandMru,
}

/// One ranked palette row (opaque to Swift, so a `Vec<FfiCommandRow>` is supported
/// — swift-bridge emits Vec support only for opaque types).
///
/// A projection of [`wolf_core::PaletteRow`]: the kind-specific payload is
/// flattened into scalar/String accessors (`command_kind` for a static row,
/// `window_index` for a switch-window row, `path` and `machine` for an open-recent
/// row; the unused fields are 0 / `""`).
pub struct FfiCommandRow {
    display: String,
    row_kind: u8,
    command_kind: u8,
    window_index: u16,
    path: String,
    machine: String,
    mru_key: String,
}

// --- FfiBufferPicker / FfiBufferRow: the buffer-picker session (opaque to Swift) ---

/// A buffer-picker session (opaque to Swift).
///
/// Assembled at [`WolfCoreHandle::buffer_picker`] from a blocking snapshot of the
/// core's listed buffers plus the live cwd; the front-end filters per keystroke
/// via [`ranked`](Self::ranked). Like [`WolfCoreHandle`] this is a
/// MAIN-THREAD-ONLY handle. Unlike the command palette it takes no per-keystroke
/// window feed and no MRU write-back — the candidate set is fixed at construction.
pub struct FfiBufferPicker {
    /// The listed buffers snapshotted at construction (the candidate source).
    buffers: Vec<BufInfo>,
    /// The live cwd at construction (used to relativize each buffer's display).
    cwd: Option<PathBuf>,
}

/// One ranked buffer row (opaque to Swift, so a `Vec<FfiBufferRow>` is supported
/// — swift-bridge emits Vec support only for opaque types).
///
/// A projection of [`wolf_core::BufferRow`]: the buffer handle, its display label,
/// and its modified flag flattened into scalar/String accessors.
pub struct FfiBufferRow {
    bufnr: i64,
    display: String,
    modified: bool,
}

// --- FfiWinInfo: one window's grid + handle + hidden flag (opaque to Swift) ---

/// One window's `(grid, win, hidden)` triple (opaque to Swift, so a
/// `Vec<FfiWinInfo>` is supported — swift-bridge emits Vec support only for opaque
/// types). A projection of [`wolf_core::WinInfo`]'s pane-relevant fields.
pub struct FfiWinInfo {
    grid: u64,
    win: i64,
    hidden: bool,
}

// --- FfiPreview: one open preview pane's window + source + body (opaque to Swift) ---

/// One open preview pane (opaque to Swift, so a `Vec<FfiPreview>` is supported —
/// swift-bridge emits Vec support only for opaque types).
///
/// A projection of one [`wolf_core::render::Snapshot::previews`] entry joined to
/// its source buffer's live `changedtick` and pushed body: the preview WINDOW handle, the
/// SOURCE Markdown buffer's number + absolute path (+ basename for the pane statusbar),
/// the base URI its page loads against, the body version the front-end reloads on, the editor
/// cursor it follows and the scroll its pane's history recorded for it.
#[derive(Debug)]
pub struct FfiPreview {
    win: i64,
    source_bufnr: i64,
    source_path: String,
    source_name: String,
    source_display_path: String,
    source_tick: u64,
    body_version: u64,
    base_uri: String,
    source_full_width: bool,
    source_cursor_line: u32,
    source_cursor_col: u32,
    history_scroll: Option<f64>,
}

// --- FfiInPlace: one edit-in-place window's page (opaque to Swift) ---

/// The page of one window of an edit pane that edits in place (opaque to Swift, so a
/// `Vec<FfiInPlace>` is supported).
///
/// A projection of one [`wolf_core::render::Snapshot::in_place`] entry joined to its buffer's
/// pushed body: the WINDOW handle, the Markdown buffer's number and absolute path, the base URI
/// its page loads against, the body version the front-end reloads on, the buffer's full-width
/// flag and the window's own cursor.
#[derive(Debug)]
pub struct FfiInPlace {
    win: i64,
    source_bufnr: i64,
    source_path: String,
    body_version: u64,
    base_uri: String,
    source_full_width: bool,
    cursor_line: u32,
    cursor_col: u32,
}

// --- FfiPushedBody: one body core pushed, read whole (opaque to Swift) ---

/// One body core pushed for a Markdown buffer, as
/// [`WolfCoreHandle::pushed_body`](WolfCoreHandle::pushed_body) read it in one snapshot read, so
/// that its HTML and its page both come from that one body, or as [`FfiInPlaceFrame::body`]
/// answers the body a frame names. `None` before a push, and once the core is shut down.
#[derive(Default)]
pub struct FfiPushedBody {
    body: Option<wolf_core::PreviewBody>,
}

// --- FfiInPlaceFrame: one edit-in-place window's frame, read whole (opaque to Swift) ---

/// One edit-in-place window's frame, as
/// [`WolfCoreHandle::in_place_frame`](WolfCoreHandle::in_place_frame) read it in one snapshot
/// read: the body the frame names, the frame's presentation, the window's match string and core's
/// question about its raw-markup blocks, so the presentation's rows are those the frame describes
/// and the body is the one whose unit tags its range names. Empty while the window has no frame,
/// and once the core is shut down.
#[derive(Default)]
pub struct FfiInPlaceFrame {
    body: Option<wolf_core::PreviewBody>,
    presentation: String,
    paint: String,
    question: String,
}

// --- FfiPreviewAsset: one image served to a preview (opaque to Swift) ---

/// An image core served to a preview's scheme handler, as
/// [`WolfCoreHandle::preview_asset`] answers it, with `found` for its `None`.
#[derive(Default)]
pub struct FfiPreviewAsset {
    found: bool,
    mime: String,
    bytes: Vec<u8>,
}

// --- FfiPreviewLink: core's classification of a clicked link (opaque to Swift) ---

/// A projection of [`wolf_core::preview::link::PreviewLink`], as
/// [`wolf_ffi_classify_preview_link`] answers it: a `preview_link_kind` discriminant and the
/// fields of its variant, `""` where the variant has none.
pub struct FfiPreviewLink {
    kind: u8,
    uri: String,
    fragment: Option<String>,
    path: String,
    reason: String,
}

// --- FfiCellShapes: one character's shapes drawn from code (opaque to Swift) ---

/// [`wolf_core::cell_shapes()`]' primitives for one character and cell, as
/// [`wolf_ffi_cell_shapes`] answers them: one column of `f64`s per kind, in core's order within
/// it. All of a cell's primitives draw in its one foreground colour, so the order across kinds
/// does not matter and no discriminant crosses.
#[derive(Default)]
pub struct FfiCellShapes {
    drawn: bool,
    rects: Vec<f64>,
    lines: Vec<f64>,
    arcs: Vec<f64>,
    polygon_points: Vec<f64>,
    polygon_ends: Vec<u32>,
    shades: Vec<f64>,
}

// --- FfiHistoryEntry: one History-menu row (opaque to Swift) ---

/// One rendered History-menu row (opaque to Swift, so a `Vec<FfiHistoryEntry>` is
/// supported — swift-bridge emits Vec support only for opaque types, exactly like
/// [`FfiPreview`]).
///
/// A projection of one [`wolf_core::MenuRow`]: the finished, disambiguated display
/// label, the STACK index to hand back to
/// [`WolfCoreHandle::history_jump`](WolfCoreHandle::history_jump), and whether this
/// row draws the checkmark.
#[derive(Debug)]
pub struct FfiHistoryEntry {
    display: String,
    index: u32,
    is_current: bool,
}

// --- FfiPaneStatus: one pane's statusbar strings (opaque to Swift) ---

/// One pane's statusbar strings — the base `filename` and the `display_path`
/// beneath it (opaque to Swift, so its Strings are read back via accessor
/// methods). A projection of [`wolf_core::PaneStatus`].
pub struct FfiPaneStatus {
    filename: String,
    display_path: String,
    abs_path: String,
}

// --- FfiWinBuffer: what one window shows, by handle (opaque to Swift) ---

/// What one window shows, as [`WolfCoreHandle::win_buffer`] reads it from core's
/// `win_buffers` map. A projection of [`wolf_core::WinBuffer`]'s path and session.
pub struct FfiWinBuffer {
    reported: bool,
    abs_path: String,
    terminal: u64,
}

// --- FfiWindowCursor: one window's cursor and top line (opaque to Swift) ---

/// One window's cursor and top line, as [`WolfCoreHandle::window_cursor`] reads them.
/// A projection of [`wolf_core::WindowCursor`], with `found` for its `None`.
#[derive(Default)]
pub struct FfiWindowCursor {
    found: bool,
    line: u32,
    col: u32,
    top_line: u32,
}

// --- FfiTerminalFrame: one session's published frame (opaque to Swift) ---

/// One terminal session's published frame, as [`WolfCoreHandle::terminal_frame`] reads
/// it, with flat per-row accessors mirroring the grid read path. Shares core's
/// [`TerminalFrame`] rather than copying its cells. Every accessor answers `0`, `false`,
/// `""` or an unset colour out of range and on the empty frame.
pub struct FfiTerminalFrame {
    frame: Option<Arc<TerminalFrame>>,
}

// --- FfiTerminalInfo: one row of the terminal list (opaque to Swift) ---

/// One live terminal, as [`WolfCoreHandle::terminal_list`] reports it: a projection of
/// [`wolf_core::TerminalInfo`] with `""` for no directory and `0` for no window.
pub struct FfiTerminalInfo {
    id: u64,
    program: String,
    name: String,
    cwd: String,
    running: bool,
    win: i64,
    in_drawer: bool,
}

// --- FfiTerminalCell: one cell of a terminal frame (opaque to Swift) ---

/// One cell of an [`FfiTerminalFrame`], with its style packed into discriminants and
/// bits. Opaque so a `Vec<FfiTerminalCell>` crosses the bridge.
pub struct FfiTerminalCell {
    text: String,
    fg: Option<Rgb>,
    bg: Option<Rgb>,
    flags: u8,
    underline: u8,
    width: u8,
}

// --- FfiCmdline: the native command line (opaque to Swift) ---

/// The native command line (`ext_cmdline`), opaque to Swift.
///
/// A projection of [`wolf_core::Cmdline`] with its content chunks already
/// flattened to a single [`text`](FfiCmdline::text) String (the cmdline is
/// flattened across the FFI; only the toast keeps styled chunks). The front-end
/// paints `firstc` + `text` with the caret at `pos` when `active`.
pub struct FfiCmdline {
    active: bool,
    firstc: String,
    prompt: String,
    text: String,
    pos: u32,
    indent: u32,
    level: u32,
}

// --- FfiPum / FfiPumItem: the completion popup (opaque to Swift) ---

/// The completion popup (`ext_popupmenu`), opaque to Swift.
///
/// A projection of [`wolf_core::Pum`]. When `anchor_grid == -1` the popup is
/// anchored to the command line and `anchor_col` is a BYTE offset into the
/// cmdline text (the front-end shows `word` primarily with `kind` as a small
/// trailing hint).
pub struct FfiPum {
    visible: bool,
    selected: i64,
    anchor_grid: i64,
    anchor_row: i64,
    anchor_col: i64,
    items: Vec<FfiPumItem>,
}

/// One completion-popup item (opaque to Swift, so a `Vec<FfiPumItem>` is
/// supported — swift-bridge emits Vec support only for opaque types).
///
/// A projection of [`wolf_core::PumItem`].
#[derive(Clone)]
pub struct FfiPumItem {
    word: String,
    kind: String,
    menu: String,
    info: String,
}

// --- FfiToast / FfiToastLine / FfiToastChunk: the message toast (opaque to Swift) ---

/// The message toast (`ext_messages`), opaque to Swift.
///
/// A projection of [`wolf_core::Toast`]. Each chunk's colors and the toast's
/// background are RESOLVED in Rust at pack time, through
/// [`wolf_core::Snapshot::toast_style`] (message color is load-bearing and must never
/// be re-resolved in Swift).
pub struct FfiToast {
    visible: bool,
    kind: String,
    lines: Vec<FfiToastLine>,
    bg: Option<Rgb>,
}

/// One toast line (opaque to Swift, so a `Vec<FfiToastLine>` is supported —
/// swift-bridge emits Vec support only for opaque types).
#[derive(Clone)]
pub struct FfiToastLine {
    chunks: Vec<FfiToastChunk>,
}

/// One styled toast chunk (opaque to Swift, so a `Vec<FfiToastChunk>` is
/// supported). Its colors are RESOLVED in Rust through
/// [`wolf_core::Snapshot::toast_style`], over `NormalFloat`'s; Swift reads them via
/// [`fg`](Self::fg) / [`bg`](Self::bg) / [`special`](Self::special).
#[derive(Clone)]
pub struct FfiToastChunk {
    text: String,
    fg: Option<Rgb>,
    bg: Option<Rgb>,
    special: Option<Rgb>,
    flags: u8,
}

// --- FfiFileSearch / FfiFileEntry: the file-picker search surface (opaque to Swift) ---

/// A live file-search session handle (opaque to Swift).
///
/// Wraps an `Option<`[`FileSearch`]`>` so
/// [`start_file_search`](WolfCoreHandle::start_file_search) stays infallible
/// across the bridge: `None` means the core was already gone at start, and
/// [`ranked`](FfiFileSearch::ranked) then yields no entries. Dropping this handle
/// drops the inner [`FileSearch`], cancelling its background traversal.
pub struct FfiFileSearch {
    search: Option<FileSearch>,
}

/// One projected tree node (opaque to Swift, so a `Vec<FfiTreeNode>` is supported
/// — swift-bridge emits Vec support only for opaque types).
///
/// Flattens [`wolf_core::tree::TreeNode`]'s two variants into a tagged struct:
/// `is_dir` discriminates, and `abs_path` is the empty string for a `Dir`.
pub struct FfiTreeNode {
    name: String,
    rel_path: String,
    abs_path: Option<PathBuf>,
    is_dir: bool,
}

// --- FfiSearch / FfiSearchProjection: the sidebar content search (opaque) ---

/// A live content-search session handle (opaque to Swift).
///
/// Wraps an `Option<`[`SearchSession`]`>` so [`WolfCoreHandle::start_search`] stays
/// infallible across the bridge: `None` means the core was gone (or `WOLF_RG_BIN`
/// unset) at start, and [`projection`](FfiSearch::projection) is then empty.
/// Dropping this handle drops the inner [`SearchSession`], cancelling the rg
/// subprocess.
pub struct FfiSearch {
    search: Option<SearchSession>,
}

/// One version of a content search's [`SearchProjection`](wolf_core::SearchProjection) as flat
/// columns (opaque to Swift), so it crosses the bridge in a fixed number of calls whatever its row
/// count. Rows run in display order: a file row, then its line rows.
#[derive(Default)]
pub struct FfiSearchProjection {
    text: String,
    text_ends: Vec<u32>,
    file_line_counts: Vec<u32>,
    line_numbers: Vec<u64>,
    line_columns: Vec<u32>,
    truncated_left: Vec<bool>,
    truncated_right: Vec<bool>,
    range_counts: Vec<u32>,
    range_starts: Vec<u32>,
    range_ends: Vec<u32>,
    notice: String,
}

/// One ranked file-search result (opaque to Swift, so a `Vec<FfiFileEntry>` is
/// supported — swift-bridge emits Vec support only for opaque types).
pub struct FfiFileEntry {
    path: PathBuf,
    display: String,
}

// --- FfiFrame: an owned, resolved snapshot of the active grid ---

/// An opaque, owned, paint-ready frame: the active grid with every cell already
/// resolved against the highlight table in Rust (never re-resolved in Swift).
pub struct FfiFrame {
    cols: u16,
    rows: u16,
    cursor_row: u16,
    cursor_col: u16,
    cursor_shape: u8,
    cursor_cell_percentage: u32,
    cursor_visible: bool,
    grid_id: u64,
    cursor_grid: u64,
    default_fg: FfiColor,
    default_bg: FfiColor,
    cursor_fill: FfiColor,
    cursor_glyph: FfiColor,
    cells: Vec<FfiCell>,
    topline: u64,
    botline: u64,
    curline: u64,
    linecount: u64,
}

// --- Color, style and clamp helpers ---

/// Bit shift for the red channel when packing an [`Rgb`] into `0x00RRGGBB`.
const RED_SHIFT: u32 = 16;
/// Bit shift for the green channel.
const GREEN_SHIFT: u32 = 8;

impl FfiGridSize {
    /// A `0x0` size, as for an absent grid.
    fn empty() -> Self {
        Self { cols: 0, rows: 0 }
    }
}

impl FfiViewport {
    /// All `0`, as for a grid no window draws into.
    fn empty() -> Self {
        Self {
            topline: 0,
            botline: 0,
            curline: 0,
            linecount: 0,
        }
    }
}

impl FfiScrollRows {
    /// All `0`, as for a window no count holds.
    fn empty() -> Self {
        Self {
            total: 0,
            above: 0,
            height: 0,
        }
    }
}

impl FfiGridCursor {
    /// A hidden cursor, all `0`, as a grid without the cursor holds.
    fn empty() -> Self {
        Self {
            visible: false,
            row: 0,
            col: 0,
            shape: cursor_shape::BLOCK,
            cell_percentage: 0,
            fill: 0,
            glyph: 0,
        }
    }
}

impl FfiColor {
    /// An unset color (`set = false`).
    fn unset() -> Self {
        Self { rgb: 0, set: false }
    }

    /// Duplicates this color (swift-bridge transparent structs are not `Copy`).
    fn dup(&self) -> Self {
        Self {
            rgb: self.rgb,
            set: self.set,
        }
    }

    /// Packs an [`Rgb`] into a set [`FfiColor`].
    fn from_rgb(c: Rgb) -> Self {
        Self {
            rgb: (u32::from(c.r) << RED_SHIFT) | (u32::from(c.g) << GREEN_SHIFT) | u32::from(c.b),
            set: true,
        }
    }

    /// Packs an `Option<Rgb>` into an [`FfiColor`] (`None` → unset).
    fn from_opt(c: Option<Rgb>) -> Self {
        c.map_or_else(Self::unset, Self::from_rgb)
    }
}

/// Packs a [`ResolvedStyle`]'s boolean attributes into the [`FfiCell::flags`]
/// bitset.
fn pack_flags(style: &ResolvedStyle) -> u8 {
    let mut f = 0u8;
    if style.bold {
        f |= flag::BOLD;
    }
    if style.italic {
        f |= flag::ITALIC;
    }
    if style.underline {
        f |= flag::UNDERLINE;
    }
    if style.undercurl {
        f |= flag::UNDERCURL;
    }
    if style.strikethrough {
        f |= flag::STRIKETHROUGH;
    }
    f
}

/// Clamps a `usize` grid dimension/coordinate into the `u16` the bridge uses.
fn clamp_u16(v: usize) -> u16 {
    u16::try_from(v).unwrap_or(u16::MAX)
}

/// Clamps a `usize` to a `u32` (saturating at `u32::MAX`), for the command-line
/// byte-offset / indent / recursion-level scalars crossing the bridge.
fn clamp_u32(v: usize) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

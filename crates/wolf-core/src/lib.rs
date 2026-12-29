//! `wolf-core` — the platform-agnostic Rust core of Wolf, a Markdown editor that
//! embeds Neovim as its editing engine.
//!
//! Core spawns a hermetic, pinned `nvim --embed`, attaches as an `ext_linegrid`
//! and `ext_multigrid` UI, folds the entire `redraw` event stream into a render-state
//! [`Snapshot`](render::Snapshot) held behind one lock, accepts abstract
//! [`InputEvent`]s, and signals the front-end (via a single [`WakeFn`]) when a
//! new frame is ready. It draws no pixels and depends on no GUI toolkit.
//!
//! ## The one hard rule
//!
//! `wolf-core` must compile with **no GUI toolkit in its dependency tree**.
//! How it is checked, and why, is in
//! `notes/crates-wolf-core-decisions.md#the-one-hard-rule`.
//!
//! ## Modules
//!
//! - [`render`]: the toolkit-agnostic render-state model and shared snapshot.
//! - [`mod@cell_shapes`]: the shapes both front-ends draw in place of the font.
//! - [`command`]: the canonical, GUI-free command registry ([`Command`]).
//! - [`command_mru`]: the global command-palette MRU cache (SQLite).
//! - [`preview_theme`]: the default preview theme (SQLite).
//! - [`buffer_picker`]: pure candidate assembly + ranking for the buffer picker.
//! - [`palette`]: pure candidate assembly + ranking for the command palette.
//! - [`mod@pane_status`]: pure display-string math for the per-pane statusbar.
//! - [`pane_model`]: each tab's pane tree, its bindings to Neovim windows, each edit pane's mode,
//!   focus, zoom, the drawer and the restore of a saved tab, which [`WolfCore::sync_panes`]
//!   advances.
//! - [`layout`]: the Neovim->shell layout-intent types ([`LayoutIntent`]).
//! - [`logging`]: the process-global stderr `tracing` subscriber
//!   ([`init_tracing`], installed once at startup, gated by `WOLF_LOG`).
//! - [`markdown`]: pure, GUI-free Markdown -> themed-HTML rendering for the
//!   preview pane (with forward-compatible per-line / per-100-column markers), and the unit
//!   table of an edit-in-place pane.
//! - [`preview`]: the preview's body render, pushed into the snapshot, the classification of a
//!   link clicked in it, and the guard on the images it loads.
//! - [`files`]: the async streaming file-list traversal and `FileSearch` session.
//! - [`licenses`]: the compiled-in licence texts of the bundled fonts and of the
//!   linked libraries, plus the constant plain-text blocks the preview document's head
//!   and the front-ends' About surfaces carry.
//! - [`mru`]: the global, directory-filtered most-recently-used file cache
//!   (the `file_mru` table of `state_dir()/wolf.sqlite`).
//! - [`nav_history`]: the pure per-pane file navigation history (back/forward)
//!   backing the History menu and the two toolbar buttons.
//! - [`recent_dirs`]: the global recent-directories MRU cache (SQLite).
//! - [`rank`]: pure fuzzy-match + ranking for the file picker.
//! - [`input`]: abstract input events and their translation to Neovim RPC.
//! - [`redraw`]: the handler that decodes Neovim's notifications, folds them into the
//!   snapshot state and carries out what each causes.
//! - [`shared`]: the cells and queues the redraw handler shares with the rest of core.
//! - [`nvim`]: spawning/supervising the captive, hermetic Neovim.
//! - [`lua_helper`]: the `init.lua` helpers core calls ([`LuaHelper`]).
//! - [`restart_budget`]: how often core restarts a crashed Neovim by itself
//!   ([`RestartBudget`], asked through [`WolfCore::may_auto_restart`]).
//! - [`search`]: the ripgrep-backed, streaming content search and its
//!   `SearchSession` (sibling of [`files`], `rg --json` subprocess in place of the
//!   walk).
//! - [`search_tree`]: the pure, toolkit-free projection of the flat match list
//!   into per-file groups plus the balanced-context line-window display math, and
//!   the capped projection a search panel draws.
//! - [`tree`]: the pure, toolkit-free hierarchical projection of the flat file
//!   list into the sidebar's per-directory children (shared by all front-ends).
//! - [`terminal`]: the terminal sessions core owns (pty, shell, libghostty-vt
//!   emulator) and the frames they publish.
//! - [`app_state`]: the application-state model, the rule that picks a
//!   directory's project state, and the restore-side helpers, reached as
//!   `wolf_core::app_state::…`.
//! - [`app_state_store`]: the application-state store ([`AppStateStore`]), the `window_state`,
//!   `session_state` and `project_state` tables of `state_dir()/wolf.sqlite`, and the focused
//!   window a front-end reports, which it keeps unsaved.
//! - [`saved_tab`]: the pure rules by which each core captures its tab for the window state.
//! - [`core_api`]: the one API both front-ends drive, [`CoreApi`], which [`WolfCore`] satisfies
//!   in process and a [`SessionClient`] through a session server.
//! - [`api`]: the in-process core, [`WolfCore`].
//! - [`session`]: the session protocol, its in-process server endpoint ([`SessionServer`]), the
//!   registry of the session servers' sockets, the daemon that serves a session on its socket,
//!   the servers' saved-state store, and the client ([`SessionClient`]) with its replica, reached
//!   as `wolf_core::session::…` but for the names re-exported here.
//! - [`config`]: the GUI-free user-preferences reader ([`WolfConfig`]).
//! - [`settings`]: the durable settings in the `settings` table of `state_dir()/wolf.sqlite`
//!   ([`SettingsStore`]), the edit-in-place setting among them.
//! - [`state`]: the platform state directory and the directories Wolf keeps under it.
//! - [`ids`]: the random IDs of a session, a window and a tab ([`SessionId`], [`WindowId`],
//!   [`TabId`]), which the window state saves and a tab's terminal sessions carry.
//! - [`file_open`]: the rules that place a path opened from outside Wolf: directory versus
//!   file, the project directory, and the pane.
//! - [`open_channel`]: the socket the `wolf` command reaches a running Wolf through, its
//!   client and the app's listener, which answers window and tab queries itself.

pub mod api;
pub mod app_state;
pub mod app_state_store;
pub mod buffer_picker;
pub mod cell_shapes;
pub mod command;
pub mod command_mru;
pub mod config;
pub mod core_api;
mod db;
pub mod file_open;
pub mod files;
mod git_listing;
mod highlight_cache;
pub mod ids;
pub mod input;
pub mod layout;
pub mod licenses;
pub mod liveness;
pub mod logging;
pub mod lua_helper;
pub mod markdown;
pub mod mru;
pub mod nav_history;
pub mod nvim;
pub mod open_channel;
pub mod palette;
pub mod pane_model;
pub mod pane_status;
pub mod preview;
pub mod preview_theme;
mod pump;
pub mod rank;
mod recency;
pub mod recent_dirs;
pub mod redraw;
pub mod render;
pub mod restart_budget;
pub mod saved_tab;
pub mod search;
pub mod search_tree;
pub mod session;
pub mod settings;
pub mod shared;
mod socket;
pub mod state;
pub mod terminal;
pub mod tree;

pub use api::{
    CloseTabAnswer, CoreConfig, CoreError, SnapshotReadGuard, UnsavedAnswer, WindowCursor,
    WolfCore, RUNTIME_THREAD_NAME,
};
pub use app_state_store::{AppStateStore, PROJECT_STATE_LIMIT};
pub use buffer_picker::{rank_buffers, BufInfo, BufferRow};
pub use cell_shapes::{
    cell_shapes, CellShape, ShapeMetrics, ShapePoint, ShapeRect, FIRST_SHAPED_CHAR,
};
pub use command::{Command, CommandSpec, MenuGroup, COMMAND_SPECS};
pub use command_mru::{CommandMru, COMMAND_MRU_LIMIT};
pub use config::{
    default_config, load_or_create, preferences_dir, Appearance, GtkTitlebarStyle, WolfConfig,
};
pub use core_api::CoreApi;
pub use file_open::{choose_pane, project_directory, OpenTarget, PaneChoice, PanePlacement};
pub use files::{FileEntry, FileSearch, FileSearchReadGuard};
pub use ids::{SessionId, TabId, WindowId, WOLF_SESSION_ID_ENV};
pub use input::{
    key_to_notation, InputEvent, Key, KeyEvent, MouseAction, MouseButton, MouseEvent,
    ScrollDirection, ScrollEvent,
};
pub use layout::{FocusDir, LayoutIntent, SplitOrientation};
pub use licenses::{
    FontLicense, LibraryLicense, FONT_LICENSES, FONT_LICENSE_NOTICES, LIBRARY_LICENSES,
    LIBRARY_LICENSE_NOTICES,
};
pub use liveness::Liveness;
pub use logging::init_tracing;
pub use lua_helper::LuaHelper;
pub use markdown::{
    code_blocks, preview_head, preview_page, render_body, render_html, render_html_with_highlights,
    theme_css, BlockHighlight, CodeBlockInfo, HighlightSpan, HighlightStyle, PreviewTheme,
    MARKDOWN_EXTENSIONS, MARKER_COLUMN_STRIDE,
};
pub use mru::{MruStore, MRU_LIMIT};
pub use nav_history::{
    derive_target, disambiguate, MenuRow, NavHistory, NavMove, NavTarget, PaneHistory, MAX_ENTRIES,
    MAX_MENU_ROWS,
};
pub use open_channel::{
    answer_query, open_socket_path, ErrorCode, OpenChannelError, OpenClient, OpenListener,
    OpenReply, OpenRequest, OpenWait, Queued, TabRow, TakenCommand, TakenRequest, WindowCommand,
    WindowQuery, WindowRow, ACCEPT_BACKOFF, OPEN_SOCKET_NAME, OPEN_SOCKET_PATH_MAX,
};
pub use palette::{rank_palette, PaletteRow, PaletteRowKind, PaletteWindow};
pub use pane_model::{
    bottom_most_leaf, drawer_up_target, drop_target, focus_origin, focus_target, may_drag_pane,
    other_pane_target, pick_initial_window, restore_targets, terminal_restore, zoomed_after,
    zoomed_other_pane_target, DrawerState, DropTarget, EditInPlaceToggle, EditMode, FocusHold,
    LayoutNode, OtherPaneTarget, OtherSide, PaneBinding, PaneEdge, PaneId, PaneLayout, PaneOp,
    PaneRect, PaneTree, PendingFocus, RestorePhase, RestoreTarget, RestoreTargets, TerminalRestore,
    ZoomEvent, DRAWER_SHARE, DROP_ZONE_SHARE, EDIT_IN_PLACE_OFF_TOAST, EDIT_IN_PLACE_ON_TOAST,
    MAX_RESTORE_DEPTH, MAX_RESTORE_LEAVES, MIN_PANE_COLS, MIN_PANE_ROWS,
};
pub use pane_status::{pane_status, PaneStatus, NO_NAME};
pub use preview_theme::PreviewThemeStore;
pub use pump::SAVE_AS_AFTER_RESTART;
pub use rank::{rank_matches, rank_matches_top_n, Match, MatchKey, MruRanks};
pub use recent_dirs::{RecentDirs, RecentFolder, RECENT_DIRS_LIMIT};
pub use redraw::{LuaNotification, LuaRequest};
pub use render::{
    Cell, Cmdline, CmdlineChunk, Cursor, CursorShape, DefaultColors, Grid, GridFrame,
    HighlightTable, HlAttr, InPlaceBodies, InPlaceFrame, InPlaceInfo, LinkFace, MarkdownCursor,
    Message, ModeInfo, PageClick, PageLand, PageScroll, Pager, PagerLand, PagerScroll, PagerSearch,
    PreviewBody, PreviewColours, PreviewGroups, PreviewInfo, Pum, PumItem, ResolvedStyle, Rgb,
    RowAt, ScratchWritten, ScrollRows, SearchMatches, SharedSnapshot, Snapshot, TabFiles,
    ThemeColors, ThemeFace, ThemeGroup, Toast, ToastChunk, UnderlineStyle, Viewport, WinBuffer,
    WinInfo,
};
pub use restart_budget::{RestartBudget, AUTO_RESTART_LIMIT, AUTO_RESTART_WINDOW};
pub use search::{
    SearchMatch, SearchOptions, SearchReadGuard, SearchSession, SearchState, SEARCH_LINE_CONTEXT,
    SEARCH_MAX_FILESIZE, SEARCH_MAX_MATCHES,
};
pub use search_tree::{
    context_window, file_label, project, project_rows, ContextWindow, ProjectedFile, ProjectedLine,
    SearchFileGroup, SearchProjection, SearchProjectionCache, SEARCH_MAX_BUDGET, SEARCH_MAX_ROWS,
};
pub use session::{ClientOptions, ServerOptions, SessionClient, SessionError, SessionServer};
pub use settings::SettingsStore;
pub use shared::WakeFn;
pub use state::{
    backup_dir, parsers_user_dir, runtime_user_dir, seed_runtime_user_dir, spell_dir, state_dir,
    INIT_USER_FILE_NAME,
};
pub use terminal::{
    terminfo_dir_from_env, TerminalCell, TerminalCellWidth, TerminalCommand, TerminalCursor,
    TerminalCursorStyle, TerminalFrame, TerminalId, TerminalInfo, TerminalMouseEvent,
    TerminalMouseKind, TerminalScrollEvent, TerminalScrollbar, TerminalTarget, TerminalUnderline,
    TERMINAL_HANGUP_GRACE, TERMINAL_PREFIX_TIMEOUT, TERMINAL_PUBLISH_INTERVAL,
    TERMINAL_RENDER_HOLD_MAX, TERMINAL_REPLY_QUEUE_MAX, TERMINAL_SCROLLBACK_LINES,
    TERMINFO_DIR_ENV,
};
pub use tree::{
    ancestors_to_reveal, children_of, node_rel_path, rel_path_for, TreeIndex, TreeNode,
};

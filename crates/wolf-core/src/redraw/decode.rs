//! Decoding: turns each notification Neovim sends core into a typed [`Event`].
//!
//! All the parsing of the wire values happens here, and so does the filesystem work a
//! notification needs: a path is canonicalized before it reaches the
//! [fold](crate::redraw::fold), which is what keeps the fold pure. A notification that would
//! change nothing and cause nothing decodes to no event at all.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use rmpv::Value;

use crate::command::Command;
use crate::layout::{LayoutIntent, SplitOrientation};
use crate::markdown::projection::SourceRange;
use crate::render::{
    Cmdline, CmdlineChunk, CursorShape, DefaultColors, HlAttr, InPlaceFrame, MarkdownCursor,
    ModeInfo, PageClick, PageLand, PageScroll, Pager, PagerLand, PagerScroll, PagerSearch,
    PreviewGroups, PreviewInfo, Pum, PumItem, Rgb, RowAt, ScrollRows, SearchGroup, SearchMatches,
    TabFiles, ThemeColors, ThemeFace, ThemeGroup, UnderlineStyle, Viewport, WinBuffer,
};
use crate::terminal::TerminalId;

/// Name of the notification carrying Neovim's UI events, which [`redraw_events`] decodes.
pub(crate) const REDRAW_EVENT: &str = "redraw";

/// Name of the out-of-band notification carrying the active buffer's absolute
/// path (`expand('%:p')`), emitted by the `WolfCurrentFile` autocmd in
/// `runtime/nvim/init.lua`.
const CURRENT_FILE_EVENT: &str = "wolf_current_file";

/// Name of the out-of-band notification carrying what every window shows, emitted by the
/// `WolfWindows` autocmds in `runtime/nvim/init.lua` (and once at setup), scheduled past the
/// change that fired them. The payload is a single msgpack array of
/// `[win, buf_name, bufnr, is_drawer, terminal_id, full_width, preview, filetype, in_place]`
/// tuples for ALL windows of EVERY tabpage (`nvim_list_wins()`), decoded into one
/// [`WindowReport`] each. `preview` is `false`, or `[source_bufnr, source_abs_path,
/// source_full_width]` for a window showing a preview scratch, whose `bufnr` is the scratch's.
/// `filetype` is the buffer's
/// `'filetype'`, and `in_place` is `false`, or `[line, char_col]`, the window's cursor, for a
/// window `wolf_set_in_place` last listed.
const WINDOWS_EVENT: &str = "wolf_windows";

/// Name of the out-of-band notification carrying the active window handle,
/// emitted by the `WolfLayout` `WinEnter` autocmd in `runtime/nvim/init.lua`.
const ACTIVE_WIN_EVENT: &str = "wolf_active_win";

/// Name of the out-of-band notification carrying a layout intent payload (a
/// split or a focus-direction move), emitted by the chord/Ex-command overrides
/// in `runtime/nvim/init.lua`.
const LAYOUT_EVENT: &str = "wolf_layout";

/// Name of the out-of-band notification carrying a command id (a user-triggered
/// `:Wolf<Pascal>` Ex-command or `require('wolf').<snake>()` Lua call), emitted by
/// the command registrations in `runtime/nvim/init.lua`, and pushed onto the sibling
/// [`CommandQueue`](crate::shared::CommandQueue).
const COMMAND_EVENT: &str = "wolf_command";

/// Name of the out-of-band notification a session server's Neovim sends for the `:qa` family,
/// carrying whether it was forced, for the server to end the session
/// (`specs/sessions.md#ending-from-neovim`). Set in the
/// [`EndRequest`](crate::shared::EndRequest) cell.
const END_SESSION_EVENT: &str = "wolf_end_session";

/// Name of the out-of-band notification carrying the captive Neovim's current
/// working directory (`getcwd()`), emitted by the `WolfDir` `DirChanged` autocmd
/// in `runtime/nvim/init.lua` (and once immediately at setup, flagged initial), and stored in
/// the [`TrackedCwd`](crate::shared::TrackedCwd) cell.
const CWD_EVENT: &str = "wolf_cwd";

/// Name of the out-of-band notification carrying the effective colors of the
/// optional `WolfCursor` / `WolfTitlebar` app-theme highlight groups, of `NormalFloat` and of
/// the preview's groups, emitted by the `WolfTheme` `ColorScheme` and `OptionSet background`
/// autocmds in `runtime/nvim/init.lua` (once immediately at setup, and at a markdown buffer's
/// `FileType` when the payload changed). The payload is flat scalars
/// (`cursor_fg, cursor_bg, titlebar_fg, titlebar_bg, float_fg, float_bg`, then
/// `g:terminal_color_0` to `_15`, then each preview group's `fg, bg` in the field order of
/// [`PreviewGroups`], then the link label's `sp`), each a packed `0xRRGGBB` color or `-1` for an
/// unset channel, then the link label's attributes as booleans in [`THEME_LABEL_FLAGS`]'s order,
/// and last `&background`. It lands in [`Snapshot::theme`](crate::render::Snapshot::theme); the
/// cursor background and the sixteen terminal colours also go to the terminal sessions.
const THEME_EVENT: &str = "wolf_theme";

/// The [`THEME_EVENT`] argument holding the first preview group's foreground, after the Wolf
/// groups' channels and the terminal colours.
const THEME_PREVIEW_AT: usize = 22;

/// The [`THEME_EVENT`] argument holding the link label's `sp`, after the preview groups'
/// channels.
const THEME_LABEL_AT: usize = 48;

/// The link label's attributes, in the order the [`THEME_EVENT`] arguments after its `sp` carry
/// them.
const THEME_LABEL_FLAGS: [&str; 9] = [
    "bold",
    "italic",
    "underline",
    "undercurl",
    "underdouble",
    "underdotted",
    "underdashed",
    "strikethrough",
    "reverse",
];

/// The [`THEME_EVENT`] argument holding `&background`, after the link label's attributes.
const THEME_BACKGROUND_AT: usize = THEME_LABEL_AT + 1 + THEME_LABEL_FLAGS.len();

/// Name of the out-of-band notification carrying a `[source_bufnr, changedtick]`
/// pair for a Markdown buffer a preview or an edit-in-place window shows, sent by the
/// `TextChanged`/`TextChangedI`/`BufWritePost` autocmds in `runtime/nvim/init.lua` when it
/// changes, and by the window scan when such a page of it opens. The fold UPSERTS the tick into
/// [`Snapshot::markdown_ticks`](crate::render::Snapshot::markdown_ticks).
const MARKDOWN_DIRTY_EVENT: &str = "wolf_markdown_dirty";

/// Name of the out-of-band notification carrying `[source_bufnr, line, char_col, win]` for a
/// Markdown buffer a preview or an edit-in-place window shows whose cursor moved OR which
/// was just entered, sent by the `CursorMoved`/`CursorMovedI`/`BufEnter`/
/// `BufWinEnter` autocmds in `runtime/nvim/init.lua`, and by the window scan when a
/// page of it opens. `line` is 1-based (`line('.')`); `char_col` is a 0-based
/// CHARACTER column (`charcol('.') - 1`), NOT a byte column; `win` is the window the cursor
/// was read from. The fold UPSERTS the pair into
/// [`Snapshot::markdown_cursors`](crate::render::Snapshot::markdown_cursors), and gives it to
/// `win`'s [`Snapshot::in_place`](crate::render::Snapshot::in_place) entry when that entry
/// shows `source_bufnr`.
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

/// Name of the out-of-band notification `init.lua`'s refit sends for a window
/// `wolf_set_in_place` last listed whose buffer took a unit table, after each change that can
/// move the window's active range (`specs/edit-in-place.md#the-refit`). The
/// payload is flat scalars, `[win, buf, tick, table_first, table_last, first_line, last_line,
/// rows, top_line, skipcol, anchor, act, seq, cells, align, to, click, click_top, cut, whole, land,
/// land_row, search, search_row]`, `seq` to `to` the window's [`PageScroll`], `click` and
/// `click_top` its [`PageClick`] and `land` and `land_row` its [`PageLand`], which the fold keeps
/// as the window's [`InPlaceFrame`](crate::render::InPlaceFrame).
const REFIT_EVENT: &str = "wolf_refit";

/// Name of the out-of-band notification `init.lua` sends with the search matches of a buffer a
/// window that edits in place shows, or of a preview scratch a window shows, as `[buf, tick,
/// matches]`, `matches` flat triples of a line, a byte offset and a byte length
/// (specs/page-search.md#search-matches). The fold upserts them into
/// [`Snapshot::search_matches`](crate::render::Snapshot::search_matches).
const SEARCH_MATCHES_EVENT: &str = "wolf_search_matches";

/// Name of the out-of-band notification `init.lua` sends for a window that shows a preview's
/// scratch, after each change to its cursor or its running counts of the pager keys
/// (`specs/init-lua-contract.md#when-wolf_pager-is-sent`). The payload is flat scalars, `[win,
/// buf, line, col, lines, follow, seq, cells, halves, pages, align, to, search, back, land,
/// land_back]`, `seq` to `to` the window's [`PagerScroll`], `search` and `back` its
/// [`PagerSearch`] while `search` is `true`, and `land` and `land_back` its [`PagerLand`], which
/// the fold keeps as the window's [`Pager`](crate::render::Pager).
const PAGER_EVENT: &str = "wolf_pager";

/// Name of the out-of-band notification carrying the tab's working directory,
/// emitted by the `WolfTabs` `DirChanged` autocmd in `runtime/nvim/init.lua` (and
/// once immediately at setup). The payload is one argument, the tab's cwd
/// (`getcwd(-1, 0)`), which lands in [`Snapshot::tab_cwd`](crate::render::Snapshot::tab_cwd).
const TAB_CWD_EVENT: &str = "wolf_tab_cwd";

/// Name of the out-of-band notification carrying the Tier-1 open-file mirror,
/// emitted by the `WolfOpenFiles` autocmds in `runtime/nvim/init.lua` (and once
/// immediately at setup). The payload is two arguments, `active_path` and
/// `files[]`, which replace [`Snapshot::open_files`](crate::render::Snapshot::open_files).
const OPEN_FILES_EVENT: &str = "wolf_open_files";

/// Name of the out-of-band notification carrying one filesystem-changing buffer
/// event, emitted by the `WolfFsEvents` autocmds (`BufWritePost`/`BufFilePost`/
/// `BufDelete`, file buffers only) in `runtime/nvim/init.lua`. The same augroup
/// also emits the path-less refocus-edge force events (`ShellCmdPost`/
/// `FocusGained`), which arrive as `[event_name, ""]`. The payload
/// is `[event_name, abs_path]`. It goes to the sibling
/// [`SearchRegistry`](crate::files::SearchRegistry), which debounces and
/// rescans every live file-search session. It touches NO snapshot state: no
/// snapshot lock, no `seq` bump, and no handler-level wake (each session's own
/// wake fires when its rescan swaps).
const FS_CHANGED_EVENT: &str = "wolf_fs_changed";

/// Name of the out-of-band notification `_G.wolf_open_terminal` in `runtime/nvim/init.lua`
/// sends for a typed `:terminal` or any shorter form down to `:te`, carrying the current window.
/// It goes to the terminal registry, which starts a session in the tab's cwd and binds it
/// there. It changes no snapshot state and fires no wake, because nothing a front-end
/// reads changes before the handler returns; the binding's own `wolf_windows` emit wakes it.
/// Which notifications wake is the condition in specs/architecture.md#the-corefront-end-contract
const TERMINAL_OPEN_EVENT: &str = "wolf_terminal_open";

/// Name of the out-of-band notification `_G.wolf_split_pane` in `runtime/nvim/init.lua` sends
/// for a split command in a terminal pane, carrying the pane's session id and `"h"` or `"v"`.
/// It goes to the terminal registry, which splits as `<C-w>s` / `<C-w>v` do there and refuses
/// the drawer. It changes no snapshot state and fires no wake, for the reason
/// [`TERMINAL_OPEN_EVENT`]'s gives: the binding's own `wolf_windows` emit wakes the front-end.
const TERMINAL_SPLIT_EVENT: &str = "wolf_terminal_split";

/// Name of the out-of-band notification carrying each window's document in screen rows, sent by
/// the `WolfScrollRows` tracking in `runtime/nvim/init.lua` when a count or a scroll changes them.
/// The payload is one list of `[win, total, above, height]` tuples for the normal windows of the
/// current tabpage, which replaces [`Snapshot::scroll_rows`](crate::render::Snapshot::scroll_rows).
const SCROLL_ROWS_EVENT: &str = "wolf_scroll_rows";

/// Name of the nvim→core barrier request, sent by `_G.wolf_sync_windows` in
/// `runtime/nvim/init.lua` straight after a synchronous `wolf_windows` emit. nvim-rs
/// applies notifications inline in its handler loop but spawns a request only after every
/// earlier notification is applied, so the answer tells Neovim that emit has landed in
/// the snapshot. The [`RedrawHandler`](crate::redraw::RedrawHandler) answers it with `nil`.
const BARRIER_REQUEST: &str = "wolf_barrier";

/// Name of the out-of-band notification the `WolfWait` tracking in `runtime/nvim/init.lua` sends
/// when waited buffers close, carrying `[ids, status]`. Each id's wait ends with `status`. It
/// touches no snapshot state and fires no wake, because nothing a front-end reads changes; the
/// condition is in specs/architecture.md#the-corefront-end-contract
const WAIT_ENDED_EVENT: &str = "wolf_wait_ended";

/// Name of the nvim→core request the `WolfWait` tracking sends when a waited buffer is hidden,
/// carrying `[ids]`. The [`RedrawHandler`](crate::redraw::RedrawHandler) answers with the ids
/// whose command is still connected, dropping the waits of the others.
const WAIT_LIVE_REQUEST: &str = "wolf_wait_live";

/// A notification `runtime/nvim/init.lua` sends core, decoded from its name by
/// [`LuaNotification::from_name`]. The decoder matches every variant, so every name `from_name`
/// decodes has a decoder; `crates/wolf-core/tests/lua_contract.rs` checks each name `init.lua`
/// sends against it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LuaNotification {
    /// [`CURRENT_FILE_EVENT`].
    CurrentFile,
    /// [`WINDOWS_EVENT`].
    Windows,
    /// [`ACTIVE_WIN_EVENT`].
    ActiveWin,
    /// [`LAYOUT_EVENT`].
    Layout,
    /// [`COMMAND_EVENT`].
    Command,
    /// [`END_SESSION_EVENT`].
    EndSession,
    /// [`CWD_EVENT`].
    Cwd,
    /// [`THEME_EVENT`].
    Theme,
    /// [`MARKDOWN_DIRTY_EVENT`].
    MarkdownDirty,
    /// [`MARKDOWN_CURSOR_EVENT`].
    MarkdownCursor,
    /// [`REFIT_EVENT`].
    Refit,
    /// [`SEARCH_MATCHES_EVENT`].
    SearchMatches,
    /// [`PAGER_EVENT`].
    Pager,
    /// [`TAB_CWD_EVENT`].
    TabCwd,
    /// [`OPEN_FILES_EVENT`].
    OpenFiles,
    /// [`FS_CHANGED_EVENT`].
    FsChanged,
    /// [`TERMINAL_OPEN_EVENT`].
    TerminalOpen,
    /// [`TERMINAL_SPLIT_EVENT`].
    TerminalSplit,
    /// [`WAIT_ENDED_EVENT`].
    WaitEnded,
    /// [`SCROLL_ROWS_EVENT`].
    ScrollRows,
}

impl LuaNotification {
    /// The notification named `name`, or `None` for a name core does not decode.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            CURRENT_FILE_EVENT => Some(Self::CurrentFile),
            WINDOWS_EVENT => Some(Self::Windows),
            ACTIVE_WIN_EVENT => Some(Self::ActiveWin),
            LAYOUT_EVENT => Some(Self::Layout),
            COMMAND_EVENT => Some(Self::Command),
            END_SESSION_EVENT => Some(Self::EndSession),
            CWD_EVENT => Some(Self::Cwd),
            THEME_EVENT => Some(Self::Theme),
            MARKDOWN_DIRTY_EVENT => Some(Self::MarkdownDirty),
            MARKDOWN_CURSOR_EVENT => Some(Self::MarkdownCursor),
            REFIT_EVENT => Some(Self::Refit),
            SEARCH_MATCHES_EVENT => Some(Self::SearchMatches),
            PAGER_EVENT => Some(Self::Pager),
            TAB_CWD_EVENT => Some(Self::TabCwd),
            OPEN_FILES_EVENT => Some(Self::OpenFiles),
            FS_CHANGED_EVENT => Some(Self::FsChanged),
            TERMINAL_OPEN_EVENT => Some(Self::TerminalOpen),
            TERMINAL_SPLIT_EVENT => Some(Self::TerminalSplit),
            WAIT_ENDED_EVENT => Some(Self::WaitEnded),
            SCROLL_ROWS_EVENT => Some(Self::ScrollRows),
            _ => None,
        }
    }
}

/// A request `runtime/nvim/init.lua` sends core, decoded from its name by
/// [`LuaRequest::from_name`]. The [`RedrawHandler`](crate::redraw::RedrawHandler) answers every
/// variant.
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

/// One notification core decodes, ready for [`RedrawFold::apply`](crate::redraw::RedrawFold::apply).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum Event {
    /// A `redraw` notification's UI events, in order.
    #[serde(skip)]
    Redraw(Vec<RedrawEvent>),
    /// `wolf_current_file`.
    CurrentFile(CurrentFile),
    /// `wolf_windows`: what every window shows.
    Windows(Vec<WindowReport>),
    /// `wolf_active_win`: the focused window.
    ActiveWin(i64),
    /// `wolf_tab_cwd`: the tab's canonical working directory, `None` when empty.
    TabCwd(Option<PathBuf>),
    /// `wolf_open_files`: the open-file mirror, every name its real path.
    OpenFiles(TabFiles),
    /// `wolf_theme`: the theme groups, and the sixteen terminal colours.
    Theme {
        /// The `WolfCursor`, `WolfTitlebar` and `NormalFloat` colours.
        theme: ThemeColors,
        /// `g:terminal_color_0` to `_15`, each `None` when unset.
        ansi: [Option<Rgb>; 16],
    },
    /// `wolf_markdown_dirty`: a previewed source's `changedtick`.
    MarkdownDirty {
        /// The source buffer.
        bufnr: i64,
        /// Its `changedtick`.
        tick: u64,
    },
    /// `wolf_markdown_cursor`: the cursor of a source a page shows.
    MarkdownCursor {
        /// The source buffer.
        bufnr: i64,
        /// Its cursor.
        cursor: MarkdownCursor,
        /// The window the cursor was read from, `None` when it does not decode.
        win: Option<i64>,
    },
    /// `wolf_refit`: the active range of a window that edits in place.
    Refit {
        /// The window.
        win: i64,
        /// What the refit reported of the window's range.
        frame: InPlaceFrame,
    },
    /// `wolf_search_matches`: the search matches of a buffer a window that edits in place shows,
    /// or of a preview scratch a window shows.
    SearchMatches {
        /// The buffer.
        bufnr: i64,
        /// Its matches, sorted, with the tick they were found at.
        matches: SearchMatches,
    },
    /// `wolf_pager`: the cursor and running counts of a window that shows a preview's scratch.
    Pager {
        /// The window.
        win: i64,
        /// What `init.lua` reported of it.
        pager: Pager,
    },
    /// `wolf_layout`, its payload `None` when it parses to no intent.
    Layout(Option<LayoutIntent>),
    /// `wolf_command`, its payload `None` for an unknown id.
    Command(Option<Command>),
    /// `wolf_end_session`: end the session.
    EndSession {
        /// Whether the end is forced, as `:qa!` is.
        force: bool,
    },
    /// `wolf_cwd`: Neovim's canonical working directory.
    Cwd {
        /// The directory.
        dir: PathBuf,
        /// Whether this is the startup emit, which is never recorded as a recent directory.
        initial: bool,
    },
    /// `wolf_fs_changed`: a buffer event that changed the filesystem.
    FsChanged {
        /// The canonical path the event names, empty for a refocus edge.
        path: PathBuf,
        /// Whether the event forces a rescan, which every event but `BufWritePost` does.
        force: bool,
    },
    /// `wolf_terminal_open`: a typed `:terminal` in window `win`.
    TerminalOpen {
        /// The window to open a terminal session in.
        win: i64,
    },
    /// `wolf_terminal_split`: a split command in a terminal pane.
    TerminalSplit {
        /// The pane's session.
        id: TerminalId,
        /// Which way to split.
        orientation: SplitOrientation,
    },
    /// `wolf_wait_ended`: waited buffers closed.
    WaitEnded {
        /// The waits that end.
        ids: Vec<u64>,
        /// The status each ends with.
        status: i32,
    },
    /// `wolf_scroll_rows`: each window's document in screen rows, keyed by window handle.
    ScrollRows(HashMap<i64, ScrollRows>),
}

/// The active buffer as `wolf_current_file` reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CurrentFile {
    /// The canonical path, `None` for an unnamed buffer or a preview scratch.
    pub path: Option<PathBuf>,
    /// `vim.bo.filetype`, empty when unknown.
    pub filetype: String,
    /// Whether the buffer is a preview scratch.
    pub is_preview: bool,
    /// Whether the buffer, or a preview's source, is full width.
    pub is_full_width: bool,
}

/// One window of a `wolf_windows` report.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WindowReport {
    /// The window handle.
    pub win: i64,
    /// The window's own buffer's `b:wolf_full_width`.
    pub full_width: bool,
    /// What the window shows.
    pub shows: WindowShows,
    /// The window's own buffer's `'filetype'`, empty when unknown.
    pub filetype: String,
    /// The window's cursor when `wolf_set_in_place` last listed the window, else `None`.
    pub in_place: Option<MarkdownCursor>,
}

/// What a reported window shows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WindowShows {
    /// A buffer that is no preview scratch.
    Buffer(WinBuffer),
    /// A preview scratch, by its source. An empty `source_path` names no document.
    Preview(PreviewInfo),
}

/// One `grid_line` cell: `text`, its highlight when the cell names one, and how many times
/// it repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridLineCell {
    /// The cell's text.
    pub text: String,
    /// The highlight id, `None` to carry the previous cell's forward.
    pub hl_id: Option<u64>,
    /// How many columns the cell fills; `0` paints nothing.
    pub repeat: u64,
}

/// One `msg_history_show` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    /// The message kind.
    pub kind: String,
    /// The `(text, attr_id)` chunks.
    pub chunks: Vec<(String, u64)>,
    /// Whether it appends to the entry before it.
    pub append: bool,
}

/// One UI event of a `redraw` notification, decoded. Each carries what the fold needs; a tuple
/// missing an argument the fold cannot do without does not decode.
#[derive(Clone, Debug, PartialEq)]
pub enum RedrawEvent {
    /// `grid_resize`.
    GridResize {
        /// The grid.
        grid: u64,
        /// Its new width.
        width: usize,
        /// Its new height.
        height: usize,
    },
    /// `grid_clear`.
    GridClear {
        /// The grid.
        grid: u64,
    },
    /// `grid_line`.
    GridLine {
        /// The grid.
        grid: u64,
        /// The row.
        row: usize,
        /// The first column.
        col_start: usize,
        /// The cells, in order.
        cells: Vec<GridLineCell>,
    },
    /// `grid_scroll`.
    GridScroll {
        /// The grid.
        grid: u64,
        /// The region's first row.
        top: usize,
        /// The row past the region.
        bot: usize,
        /// The region's first column.
        left: usize,
        /// The column past the region.
        right: usize,
        /// How many rows it scrolls, up when positive.
        rows: i64,
    },
    /// `grid_destroy`.
    GridDestroy {
        /// The grid.
        grid: u64,
    },
    /// `hl_attr_define`.
    HlAttrDefine {
        /// The highlight id.
        id: u64,
        /// Its RGB attributes.
        attr: HlAttr,
    },
    /// `hl_group_set` naming a search group's highlight; no other group's is decoded.
    HlGroupSet {
        /// The group.
        group: SearchGroup,
        /// The highlight id it draws in.
        id: u64,
    },
    /// `default_colors_set`.
    DefaultColorsSet(DefaultColors),
    /// `mode_info_set`.
    ModeInfoSet(Vec<ModeInfo>),
    /// `mode_change`.
    ModeChange {
        /// The index into the mode infos.
        mode_idx: usize,
    },
    /// `grid_cursor_goto`.
    GridCursorGoto {
        /// The grid.
        grid: u64,
        /// The row.
        row: usize,
        /// The column.
        col: usize,
    },
    /// `win_pos`.
    WinPos {
        /// The window's grid.
        grid: u64,
        /// The window handle, `0` when it does not decode.
        win: i64,
        /// The first row on the outer grid.
        start_row: usize,
        /// The first column on the outer grid.
        start_col: usize,
        /// The width.
        width: usize,
        /// The height.
        height: usize,
    },
    /// `win_viewport`.
    WinViewport {
        /// The window's grid.
        grid: u64,
        /// The window handle, `0` when it does not decode.
        win: i64,
        /// The viewport.
        viewport: Viewport,
    },
    /// `win_hide`.
    WinHide {
        /// The window's grid.
        grid: u64,
    },
    /// `win_close`.
    WinClose {
        /// The window's grid.
        grid: u64,
    },
    /// `cmdline_show`, as the active command line it shows.
    CmdlineShow(Cmdline),
    /// `cmdline_pos`, each part `None` when absent.
    CmdlinePos {
        /// The cursor position.
        pos: Option<usize>,
        /// The nesting level.
        level: Option<u32>,
    },
    /// `cmdline_hide`.
    CmdlineHide,
    /// `popupmenu_show`, as the visible menu it shows.
    PopupmenuShow(Pum),
    /// `popupmenu_select`.
    PopupmenuSelect {
        /// The selected item, `-1` for none.
        selected: i64,
    },
    /// `popupmenu_hide`.
    PopupmenuHide,
    /// `msg_show`.
    MsgShow {
        /// The message kind, empty when absent.
        kind: String,
        /// The `(text, attr_id)` chunks.
        chunks: Vec<(String, u64)>,
        /// Whether it replaces the last message.
        replace_last: bool,
        /// Whether it appends to the last message.
        append: bool,
        /// The message id, `0` for none.
        id: i64,
    },
    /// `msg_clear`.
    MsgClear,
    /// `msg_history_show`, its entries `None` when they are not an array.
    MsgHistoryShow(Option<Vec<HistoryEntry>>),
    /// `flush`: the end of a screen update.
    Flush,
}

/// Decodes each of Neovim's notifications into an [`Event`], keeping the open-file real paths.
#[derive(Default)]
pub(crate) struct Decoder {
    /// The real path of each buffer name the last `wolf_open_files` carried, keyed by the name.
    real_paths: HashMap<String, PathBuf>,
}

impl Decoder {
    /// The event notification `name` with `args` carries, or `None` for a name core does not
    /// decode and for a notification that would change nothing and cause nothing.
    pub(crate) fn decode(&mut self, name: &str, args: Vec<Value>) -> Option<Event> {
        if name == REDRAW_EVENT {
            return Some(Event::Redraw(redraw_events(args)));
        }
        match LuaNotification::from_name(name)? {
            LuaNotification::CurrentFile => Some(Event::CurrentFile(current_file(&args))),
            LuaNotification::Windows => Some(Event::Windows(windows(&args))),
            LuaNotification::ActiveWin => args.first().and_then(ext_handle).map(Event::ActiveWin),
            LuaNotification::Layout => Some(Event::Layout(
                args.first().and_then(LayoutIntent::from_payload),
            )),
            LuaNotification::Command => Some(Event::Command(
                args.first()
                    .and_then(Value::as_str)
                    .and_then(Command::from_id),
            )),
            LuaNotification::EndSession => Some(Event::EndSession {
                force: args.first().and_then(Value::as_bool).unwrap_or(false),
            }),
            LuaNotification::Cwd => {
                let dir = canonical(args.first().and_then(Value::as_str))?;
                let initial = matches!(args.get(1).and_then(Value::as_bool), Some(true));
                Some(Event::Cwd { dir, initial })
            }
            LuaNotification::Theme => Some(theme(&args)),
            LuaNotification::MarkdownDirty => Some(Event::MarkdownDirty {
                bufnr: args.first().and_then(ext_handle)?,
                tick: args.get(1).and_then(Value::as_u64)?,
            }),
            LuaNotification::MarkdownCursor => {
                let bufnr = args.first().and_then(ext_handle)?;
                let line = args.get(1).and_then(Value::as_u64)?;
                let col = args.get(2).and_then(Value::as_u64)?;
                // Saturates, so an absurd value never truncates into a small one.
                let cursor = MarkdownCursor {
                    line: u32::try_from(line).unwrap_or(u32::MAX),
                    col: u32::try_from(col).unwrap_or(u32::MAX),
                };
                let win = args.get(3).and_then(ext_handle);
                Some(Event::MarkdownCursor { bufnr, cursor, win })
            }
            LuaNotification::Refit => refit(&args),
            LuaNotification::SearchMatches => search_matches(&args),
            LuaNotification::Pager => pager(&args),
            LuaNotification::TabCwd => Some(Event::TabCwd(canonical(
                args.first().and_then(Value::as_str),
            ))),
            LuaNotification::OpenFiles => Some(Event::OpenFiles(self.open_files(&args))),
            LuaNotification::FsChanged => {
                // Not render state: the fold names no facet and no wake for it.
                // See notes/crates/wolf-core/src/redraw/decode.rs.md#fs-change-events
                let pair = args.first().and_then(Value::as_array)?;
                let force = pair
                    .first()
                    .and_then(Value::as_str)
                    .is_some_and(|event| event != "BufWritePost");
                let path = pair.get(1).and_then(Value::as_str)?;
                let path = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
                Some(Event::FsChanged { path, force })
            }
            LuaNotification::TerminalOpen => args
                .first()
                .and_then(ext_handle)
                .map(|win| Event::TerminalOpen { win }),
            LuaNotification::TerminalSplit => {
                let id = args.first().and_then(Value::as_u64).filter(|id| *id > 0)?;
                let orientation = match args.get(1).and_then(Value::as_str) {
                    Some("h") => SplitOrientation::Horizontal,
                    Some("v") => SplitOrientation::Vertical,
                    _ => return None,
                };
                Some(Event::TerminalSplit {
                    id: TerminalId(id),
                    orientation,
                })
            }
            LuaNotification::WaitEnded => Some(Event::WaitEnded {
                ids: wait_ids(args.first()),
                status: args
                    .get(1)
                    .and_then(Value::as_i64)
                    .and_then(|s| i32::try_from(s).ok())
                    .unwrap_or(1),
            }),
            LuaNotification::ScrollRows => Some(Event::ScrollRows(scroll_rows(&args))),
        }
    }

    /// Decodes a `wolf_open_files` notification: `active_path`, the current window's buffer
    /// name (empty → `None`), and `files`, an array of the file-backed (non-empty, non-preview)
    /// listed buffer names.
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
    fn open_files(&mut self, args: &[Value]) -> TabFiles {
        let mut carried = HashMap::new();
        let known = &mut self.real_paths;
        let active = args
            .first()
            .and_then(Value::as_str)
            .and_then(|name| real_path(name, known, &mut carried));
        let files = args
            .get(1)
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter_map(|name| real_path(name, known, &mut carried))
                    .collect()
            })
            .unwrap_or_default();
        self.real_paths = carried;
        TabFiles { active, files }
    }
}

/// `dir` canonicalized, falling back to `dir` itself when that fails (e.g. it no longer
/// exists), or `None` for an empty or missing one: core keys on canonical paths, as the file
/// picker emits them.
fn canonical(dir: Option<&str>) -> Option<PathBuf> {
    let dir = dir.filter(|dir| !dir.is_empty())?;
    Some(std::fs::canonicalize(dir).unwrap_or_else(|_| PathBuf::from(dir)))
}

/// Decodes a `wolf_current_file` notification. The first argument is `expand('%:p')`, the
/// second `vim.bo.filetype`, the third whether the buffer is a preview scratch (it carries
/// `b:wolf_preview_source`) and the fourth whether it is full width (for a preview scratch, its
/// SOURCE buffer's flag). A missing argument maps to empty or `false`.
fn current_file(args: &[Value]) -> CurrentFile {
    CurrentFile {
        path: canonical(args.first().and_then(Value::as_str)),
        filetype: args
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        is_preview: args.get(2).and_then(Value::as_bool).unwrap_or(false),
        is_full_width: args.get(3).and_then(Value::as_bool).unwrap_or(false),
    }
}

/// Decodes a `wolf_scroll_rows` notification's single list, one entry per
/// `[win, total, above, height]` tuple. `win` decodes by [`ext_handle`], and an element without
/// one is skipped; a count that does not decode reads `0`.
fn scroll_rows(args: &[Value]) -> HashMap<i64, ScrollRows> {
    let Some(list) = args.first().and_then(Value::as_array) else {
        return HashMap::new();
    };
    list.iter()
        .filter_map(Value::as_array)
        .filter_map(|tuple| {
            let win = tuple.first().and_then(ext_handle)?;
            let count = |i: usize| tuple.get(i).and_then(Value::as_u64).unwrap_or_default();
            let rows = ScrollRows {
                total: count(1),
                above: count(2),
                height: count(3),
            };
            Some((win, rows))
        })
        .collect()
}

/// Decodes a `wolf_search_matches` notification, or `None` when `buf` is no handle, `tick` no
/// unsigned integer or `matches` no array. The array is read as triples of a line, a start and
/// a length, each saturating at `u32::MAX`; a triple holding anything but unsigned integers,
/// and a trailing partial one, are skipped.
fn search_matches(args: &[Value]) -> Option<Event> {
    let count = |v: &Value| v.as_u64().map(|n| u32::try_from(n).unwrap_or(u32::MAX));
    let mut ranges: Vec<SourceRange> = args
        .get(2)?
        .as_array()?
        .chunks_exact(3)
        .filter_map(|triple| {
            let start = count(&triple[1])?;
            Some(SourceRange {
                line: count(&triple[0])?,
                start,
                end: start.saturating_add(count(&triple[2])?),
            })
        })
        .collect();
    ranges.sort_unstable_by_key(|r| (r.line, r.start));
    Some(Event::SearchMatches {
        bufnr: args.first().and_then(ext_handle)?,
        matches: SearchMatches {
            tick: args.get(1).and_then(Value::as_u64)?,
            ranges: Arc::new(ranges),
        },
    })
}

/// Decodes a `wolf_refit` notification, or `None` when `win` or `buf` is no handle, `anchor`,
/// `cells`, `land_row` or `search_row` no integer, `to` no string, `click_top` no number, `cut`,
/// `whole` or `search` no boolean or another argument no unsigned integer. Each line and count
/// saturates at `u32::MAX`, and `anchor` at `i32`'s bounds. `to` maps `"top"`, `"middle"` and
/// `"bottom"`, and any other string to `None`, and a `land_row` or `search_row` below `0` or above
/// `u32::MAX` gives no row.
fn refit(args: &[Value]) -> Option<Event> {
    let count = |at: usize| {
        args.get(at)
            .and_then(Value::as_u64)
            .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
    };
    Some(Event::Refit {
        win: args.first().and_then(ext_handle)?,
        frame: InPlaceFrame {
            source_bufnr: args.get(1).and_then(ext_handle)?,
            tick: args.get(2).and_then(Value::as_u64)?,
            table_first: count(3)?,
            table_last: count(4)?,
            first_line: count(5)?,
            last_line: count(6)?,
            rows: count(7)?,
            top_line: count(8)?,
            skipcol: count(9)?,
            cut: args.get(18).and_then(Value::as_bool)?,
            anchor: args
                .get(10)
                .and_then(Value::as_i64)
                .map(|n| i32::try_from(n).unwrap_or(if n < 0 { i32::MIN } else { i32::MAX }))?,
            act: args.get(11).and_then(Value::as_u64)?,
            body_version: 0,
            scroll: PageScroll {
                seq: args.get(12).and_then(Value::as_u64)?,
                cells: args.get(13).and_then(Value::as_i64)?,
                align: args.get(14).and_then(Value::as_u64)?,
                to: match args.get(15).and_then(Value::as_str)? {
                    "top" => Some(RowAt::Top),
                    "middle" => Some(RowAt::Middle),
                    "bottom" => Some(RowAt::Bottom),
                    _ => None,
                },
            },
            click: PageClick {
                seq: args.get(16).and_then(Value::as_u64)?,
                top: args.get(17).and_then(Value::as_f64)?,
            },
            whole: args.get(19).and_then(Value::as_bool)?,
            land: PageLand {
                seq: args.get(20).and_then(Value::as_u64)?,
                row: u32::try_from(args.get(21).and_then(Value::as_i64)?).ok(),
            },
            search: args.get(22).and_then(Value::as_bool)?,
            search_row: u32::try_from(args.get(23).and_then(Value::as_i64)?).ok(),
        },
    })
}

/// Decodes a `wolf_pager` notification, or `None` when `win` or `buf` is no handle, `cells`,
/// `halves` or `pages` no integer, `to` no string, `search`, `back` or `land_back` no boolean or
/// another argument no unsigned integer. Each line and count saturates at `u32::MAX`. `to` maps
/// `"top"`, `"middle"` and `"bottom"`, and any other string to `None`.
fn pager(args: &[Value]) -> Option<Event> {
    let count = |at: usize| {
        args.get(at)
            .and_then(Value::as_u64)
            .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
    };
    let search = args.get(12).and_then(Value::as_bool)?;
    let back = args.get(13).and_then(Value::as_bool)?;
    Some(Event::Pager {
        win: args.first().and_then(ext_handle)?,
        pager: Pager {
            scratch_bufnr: args.get(1).and_then(ext_handle)?,
            line: count(2)?,
            col: count(3)?,
            lines: count(4)?,
            follow: args.get(5).and_then(Value::as_u64)?,
            scroll: PagerScroll {
                seq: args.get(6).and_then(Value::as_u64)?,
                cells: args.get(7).and_then(Value::as_i64)?,
                halves: args.get(8).and_then(Value::as_i64)?,
                pages: args.get(9).and_then(Value::as_i64)?,
                align: args.get(10).and_then(Value::as_u64)?,
                to: match args.get(11).and_then(Value::as_str)? {
                    "top" => Some(RowAt::Top),
                    "middle" => Some(RowAt::Middle),
                    "bottom" => Some(RowAt::Bottom),
                    _ => None,
                },
            },
            search: search.then_some(PagerSearch { back }),
            land: PagerLand {
                seq: args.get(14).and_then(Value::as_u64)?,
                back: args.get(15).and_then(Value::as_bool)?,
            },
        },
    })
}

/// Decodes a `wolf_windows` notification's single list, one [`WindowReport`] per element.
///
/// `win` decodes by [`ext_handle`], and an element without one is skipped. `bufnr` decodes by
/// [`ext_handle`] defaulting `0`, `is_drawer` and `full_width` default `false`, and the terminal
/// session is a positive integer, anything else `None`. A buffer's name is canonicalized with a
/// raw fallback, `None` when empty. A preview's `source_path` is kept as given, and a source
/// bufnr that does not decode gives an empty one, which names no document. `filetype` is empty
/// when missing. An `in_place` array whose first two elements are unsigned integers gives that
/// cursor, each saturating at `u32::MAX`; any other array gives the default cursor, and anything
/// else `None`.
fn windows(args: &[Value]) -> Vec<WindowReport> {
    let Some(entries) = args.first().and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut report = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(entry) = entry.as_array() else {
            continue;
        };
        let Some(win) = entry.first().and_then(ext_handle) else {
            continue;
        };
        let full_width = entry.get(5).and_then(Value::as_bool).unwrap_or(false);
        let shows = if let Some(preview) = entry.get(6).and_then(Value::as_array) {
            let source = preview.first().and_then(ext_handle);
            let source_path = source
                .and_then(|_| preview.get(1).and_then(Value::as_str))
                .map(PathBuf::from)
                .unwrap_or_default();
            WindowShows::Preview(PreviewInfo {
                source_bufnr: source.unwrap_or_default(),
                source_path,
                source_full_width: preview.get(2).and_then(Value::as_bool).unwrap_or(false),
                scratch_bufnr: entry.get(2).and_then(ext_handle).unwrap_or_default(),
            })
        } else {
            WindowShows::Buffer(WinBuffer {
                bufnr: entry.get(2).and_then(ext_handle).unwrap_or_default(),
                path: canonical(entry.get(1).and_then(Value::as_str)),
                is_drawer: entry.get(3).and_then(Value::as_bool).unwrap_or(false),
                terminal: entry
                    .get(4)
                    .and_then(Value::as_u64)
                    .filter(|id| *id > 0)
                    .map(TerminalId),
            })
        };
        let filetype = entry
            .get(7)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let in_place = entry.get(8).and_then(Value::as_array).map(|cursor| {
            let line = cursor.first().and_then(Value::as_u64);
            let col = cursor.get(1).and_then(Value::as_u64);
            match (line, col) {
                (Some(line), Some(col)) => MarkdownCursor {
                    line: u32::try_from(line).unwrap_or(u32::MAX),
                    col: u32::try_from(col).unwrap_or(u32::MAX),
                },
                _ => MarkdownCursor::default(),
            }
        });
        report.push(WindowReport {
            win,
            full_width,
            shows,
            filetype,
            in_place,
        });
    }
    report
}

/// Decodes a `wolf_theme` notification. A value is a colour only when it is a valid 24-bit
/// colour (`0..=0xFF_FFFF`); anything else, the `-1` sentinel and a missing argument included,
/// maps to `None`. A `background` other than `dark` or `light` gives no `dark`.
fn theme(args: &[Value]) -> Event {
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

    let group = |at: usize| ThemeGroup {
        fg: channel(args.get(at)),
        bg: channel(args.get(at + 1)),
    };
    let preview = |n: usize| group(THEME_PREVIEW_AT + 2 * n);
    let flag = |name: &str| {
        THEME_LABEL_FLAGS
            .iter()
            .position(|known| *known == name)
            .and_then(|n| args.get(THEME_LABEL_AT + 1 + n))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let underline = [
        ("underline", UnderlineStyle::Solid),
        ("undercurl", UnderlineStyle::Wavy),
        ("underdouble", UnderlineStyle::Double),
        ("underdotted", UnderlineStyle::Dotted),
        ("underdashed", UnderlineStyle::Dashed),
    ]
    .into_iter()
    .find(|(name, _)| flag(name))
    .map(|(_, style)| style);
    let label = preview(6);
    Event::Theme {
        theme: ThemeColors {
            cursor: group(0),
            titlebar: group(2),
            normal_float: group(4),
            preview: PreviewGroups {
                headings: std::array::from_fn(preview),
                link_label: ThemeFace {
                    fg: label.fg,
                    bg: label.bg,
                    sp: channel(args.get(THEME_LABEL_AT)),
                    bold: flag("bold"),
                    italic: flag("italic"),
                    underline,
                    strikethrough: flag("strikethrough"),
                    reverse: flag("reverse"),
                },
                inline_code: preview(7),
                code_block: preview(8),
                raw_block: preview(9),
                quote: preview(10),
                separator: preview(11),
                status_line: preview(12),
            },
            dark: match args.get(THEME_BACKGROUND_AT).and_then(Value::as_str) {
                Some("dark") => Some(true),
                Some("light") => Some(false),
                _ => None,
            },
        },
        ansi: std::array::from_fn(|i| channel(args.get(6 + i))),
    }
}

/// The real path of the buffer name `name`, `None` for an empty one: taken from `carried`, the
/// real paths of the `wolf_open_files` being decoded, else moved from `known`, those of the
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
    // See notes/crates/wolf-core/src/redraw/decode.rs.md#open-file-real-paths
    let path = known
        .remove(name)
        .unwrap_or_else(|| std::fs::canonicalize(name).unwrap_or_else(|_| PathBuf::from(name)));
    carried.insert(name.to_owned(), path.clone());
    Some(path)
}

/// The wait ids in `value`, an array of integers; anything else is skipped.
pub(crate) fn wait_ids(value: Option<&Value>) -> Vec<u64> {
    value
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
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

/// Decodes a `redraw` notification's `batch` into its UI events, in order: one per argument
/// tuple of each event the fold handles, with an unknown name or a tuple that does not decode
/// dropped.
///
/// Multigrid routing: `grid_resize`/`grid_clear`/`grid_line`/`grid_scroll`/
/// `grid_cursor_goto` carry their target grid id in `params[0]`; the window
/// events (`win_pos`/`win_viewport`/`win_hide`/`win_close`/`grid_destroy`)
/// carry it likewise.
///
/// Intentionally dropped (the surface is not rendered, or the info is redundant under the
/// current option set): `win_float_pos` / `win_external_pos` / `msg_set_pos`
/// (floats/external windows are not rendered; message placement is handled natively);
/// `cmdline_special_char` (the `?`/`^R` insert-hint char, a known limitation);
/// `cmdline_block_show` / `cmdline_block_append` / `cmdline_block_hide`
/// (interactive `:function` blocks, a known limitation); `msg_showmode` /
/// `msg_showcmd` (showcmd off) / `msg_ruler` (ruler off).
#[must_use]
pub fn redraw_events(batch: Vec<Value>) -> Vec<RedrawEvent> {
    let mut events = Vec::new();
    for event in batch {
        let Value::Array(parts) = event else { continue };
        let mut it = parts.into_iter();
        let Some(Value::String(name)) = it.next() else {
            continue;
        };
        let Some(name) = name.into_str() else {
            continue;
        };
        // The remaining items are one-or-more argument tuples, each an array.
        for call in it {
            let Value::Array(params) = call else { continue };
            if let Some(event) = redraw_event(&name, params) {
                events.push(event);
            }
        }
    }
    events
}

/// Decodes one argument tuple of the UI event `name`.
fn redraw_event(name: &str, params: Vec<Value>) -> Option<RedrawEvent> {
    match name {
        "grid_resize" => {
            // [grid, width, height]
            Some(RedrawEvent::GridResize {
                grid: params.first().and_then(Value::as_u64)?,
                width: params.get(1).and_then(Value::as_u64)? as usize,
                height: params.get(2).and_then(Value::as_u64)? as usize,
            })
        }
        "grid_clear" => Some(RedrawEvent::GridClear {
            grid: params.first().and_then(Value::as_u64)?,
        }),
        "grid_line" => grid_line(params),
        "grid_scroll" => {
            // [grid, top, bot, left, right, rows, cols]
            let usize_at = |i: usize| params.get(i).and_then(Value::as_u64).map(|v| v as usize);
            Some(RedrawEvent::GridScroll {
                grid: params.first().and_then(Value::as_u64)?,
                top: usize_at(1)?,
                bot: usize_at(2)?,
                left: usize_at(3)?,
                right: usize_at(4)?,
                rows: params.get(5).and_then(Value::as_i64)?,
            })
        }
        "grid_destroy" => Some(RedrawEvent::GridDestroy {
            grid: params.first().and_then(Value::as_u64)?,
        }),
        "hl_attr_define" => hl_attr_define(params),
        "hl_group_set" => {
            // [name, hl_id]
            let group = match params.first().and_then(Value::as_str)? {
                "Search" => SearchGroup::Search,
                "CurSearch" => SearchGroup::CurSearch,
                _ => return None,
            };
            Some(RedrawEvent::HlGroupSet {
                group,
                id: params.get(1).and_then(Value::as_u64)?,
            })
        }
        "default_colors_set" => {
            // [rgb_fg, rgb_bg, rgb_sp, cterm_fg, cterm_bg]
            let rgb = |i: usize| {
                params
                    .get(i)
                    .and_then(Value::as_u64)
                    .map(|p| Rgb::from_packed(p as u32))
            };
            Some(RedrawEvent::DefaultColorsSet(DefaultColors {
                fg: rgb(0),
                bg: rgb(1),
                special: rgb(2),
            }))
        }
        "mode_info_set" => mode_info_set(params),
        "mode_change" => {
            // [mode_name, mode_idx]
            Some(RedrawEvent::ModeChange {
                mode_idx: params.get(1).and_then(Value::as_u64)? as usize,
            })
        }
        "grid_cursor_goto" => {
            // [grid, row, col]
            Some(RedrawEvent::GridCursorGoto {
                grid: params.first().and_then(Value::as_u64)?,
                row: params.get(1).and_then(Value::as_u64)? as usize,
                col: params.get(2).and_then(Value::as_u64)? as usize,
            })
        }
        "win_pos" => {
            // [grid, win, start_row, start_col, width, height]
            let usize_at =
                |i: usize| params.get(i).and_then(Value::as_u64).unwrap_or_default() as usize;
            Some(RedrawEvent::WinPos {
                grid: params.first().and_then(Value::as_u64)?,
                win: params.get(1).and_then(ext_handle).unwrap_or_default(),
                start_row: usize_at(2),
                start_col: usize_at(3),
                width: usize_at(4),
                height: usize_at(5),
            })
        }
        "win_viewport" => {
            // [grid, win, topline, botline, curline, curcol, line_count, ...]
            let u64_at = |i: usize| params.get(i).and_then(Value::as_u64).unwrap_or_default();
            Some(RedrawEvent::WinViewport {
                grid: params.first().and_then(Value::as_u64)?,
                win: params.get(1).and_then(ext_handle).unwrap_or_default(),
                viewport: Viewport {
                    topline: u64_at(2),
                    botline: u64_at(3),
                    curline: u64_at(4),
                    curcol: u64_at(5),
                    linecount: u64_at(6),
                },
            })
        }
        "win_hide" => Some(RedrawEvent::WinHide {
            grid: params.first().and_then(Value::as_u64)?,
        }),
        "win_close" => Some(RedrawEvent::WinClose {
            grid: params.first().and_then(Value::as_u64)?,
        }),
        "cmdline_show" => Some(cmdline_show(&params)),
        "cmdline_pos" => {
            // [pos, level]
            Some(RedrawEvent::CmdlinePos {
                pos: params.first().and_then(Value::as_u64).map(|v| v as usize),
                level: params.get(1).and_then(Value::as_u64).map(|v| v as u32),
            })
        }
        "cmdline_hide" => Some(RedrawEvent::CmdlineHide),
        "popupmenu_show" => Some(popupmenu_show(&params)),
        "popupmenu_select" => Some(RedrawEvent::PopupmenuSelect {
            selected: params.first().and_then(Value::as_i64)?,
        }),
        "popupmenu_hide" => Some(RedrawEvent::PopupmenuHide),
        "msg_show" => Some(msg_show(&params)),
        "msg_clear" => Some(RedrawEvent::MsgClear),
        "msg_history_show" => Some(msg_history_show(&params)),
        "flush" => Some(RedrawEvent::Flush),
        _ => None,
    }
}

/// Decodes a `grid_line` tuple, `[grid, row, col_start, cells, wrap]`, each cell
/// `[text] | [text, hl_id] | [text, hl_id, repeat]`. A cell whose text is not a string is
/// skipped.
fn grid_line(params: Vec<Value>) -> Option<RedrawEvent> {
    let mut it = params.into_iter();
    let grid = it.next().as_ref().and_then(Value::as_u64)?;
    let row = it.next().as_ref().and_then(Value::as_u64)? as usize;
    let col_start = it.next().as_ref().and_then(Value::as_u64)? as usize;
    let Some(Value::Array(cells)) = it.next() else {
        return None;
    };
    let cells = cells
        .into_iter()
        .filter_map(|cell| {
            let Value::Array(parts) = cell else {
                return None;
            };
            let text = match parts.first() {
                Some(Value::String(s)) => s.as_str().unwrap_or("").to_string(),
                _ => return None,
            };
            Some(GridLineCell {
                text,
                hl_id: parts.get(1).and_then(Value::as_u64),
                // nvim emits `repeat` 0 (a `[" ", 0, 0]` clear-to-EOL cell) as a no-op; clamping it
                // to 1 paints a space past the span that nvim never repaints.
                repeat: parts.get(2).and_then(Value::as_u64).unwrap_or(1),
            })
        })
        .collect();
    Some(RedrawEvent::GridLine {
        grid,
        row,
        col_start,
        cells,
    })
}

/// Decodes an `hl_attr_define` tuple, `[id, rgb_attrs, cterm_attrs, info]`.
fn hl_attr_define(params: Vec<Value>) -> Option<RedrawEvent> {
    let mut it = params.into_iter();
    let id = it.next().as_ref().and_then(Value::as_u64)?;
    let Some(Value::Map(rgb)) = it.next() else {
        return None;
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
    Some(RedrawEvent::HlAttrDefine { id, attr })
}

/// Decodes a `mode_info_set` tuple, `[cursor_style_enabled, mode_info_array]`.
fn mode_info_set(params: Vec<Value>) -> Option<RedrawEvent> {
    let mut it = params.into_iter();
    let _enabled = it.next();
    let Some(Value::Array(modes)) = it.next() else {
        return None;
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
    Some(RedrawEvent::ModeInfoSet(infos))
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

/// Decodes a `cmdline_show` tuple, `[content, pos, firstc, prompt, indent, level]`.
fn cmdline_show(params: &[Value]) -> RedrawEvent {
    let string_at = |i: usize| {
        params
            .get(i)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    RedrawEvent::CmdlineShow(Cmdline {
        active: true,
        firstc: string_at(2),
        prompt: string_at(3),
        content: params
            .first()
            .map(parse_content_chunks)
            .unwrap_or_default()
            .into_iter()
            .map(|(text, attr_id)| CmdlineChunk { text, attr_id })
            .collect(),
        pos: params.get(1).and_then(Value::as_u64).unwrap_or(0) as usize,
        indent: params.get(4).and_then(Value::as_u64).unwrap_or(0) as usize,
        level: params.get(5).and_then(Value::as_u64).unwrap_or(0) as u32,
    })
}

/// Decodes a `popupmenu_show` tuple, `[items, selected, row, col, grid]`, each item
/// `[word, kind, menu, info]`.
fn popupmenu_show(params: &[Value]) -> RedrawEvent {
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
    let signed_at =
        |i: usize, default: i64| params.get(i).and_then(Value::as_i64).unwrap_or(default);
    RedrawEvent::PopupmenuShow(Pum {
        visible: true,
        items,
        selected: signed_at(1, -1),
        row: signed_at(2, 0),
        col: signed_at(3, 0),
        grid: signed_at(4, 0),
    })
}

/// Decodes a `msg_show` tuple, `[kind, content, replace_last, history, append, id, trigger]`.
/// It always decodes, since the fold changes state for every one.
fn msg_show(params: &[Value]) -> RedrawEvent {
    RedrawEvent::MsgShow {
        kind: params
            .first()
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        chunks: params.get(1).map(parse_content_chunks).unwrap_or_default(),
        replace_last: params.get(2).and_then(Value::as_bool).unwrap_or(false),
        append: params.get(4).and_then(Value::as_bool).unwrap_or(false),
        // Integer id only; a string/absent id is treated as 0 (no replace-by-id).
        id: params.get(5).and_then(Value::as_i64).unwrap_or(0),
    }
}

/// Decodes a `msg_history_show` tuple, `[entries, prev_cmd]`, each entry
/// `[kind, content, append]`. It always decodes, since the fold changes state for every one.
fn msg_history_show(params: &[Value]) -> RedrawEvent {
    let entries = params.first().and_then(Value::as_array).map(|entries| {
        entries
            .iter()
            .filter_map(|entry| {
                let parts = entry.as_array()?;
                Some(HistoryEntry {
                    kind: parts
                        .first()
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    chunks: parts.get(1).map(parse_content_chunks).unwrap_or_default(),
                    append: parts.get(2).and_then(Value::as_bool).unwrap_or(false),
                })
            })
            .collect()
    });
    RedrawEvent::MsgHistoryShow(entries)
}

//! [`CoreApi`]: the one API a front-end drives core through, which [`WolfCore`] satisfies in
//! process and [`SessionClient`](crate::SessionClient) through a session server.
//!
//! Each method's contract is the `WolfCore` method of its name. Through a client a method takes
//! one of the routes `specs/sessions.md#the-client` names: the replica's published snapshot or
//! its records, the session state, the terminal frames, the queues the server forwards, the
//! client's own machine for the recent folders and commands, the searches its server streams, an
//! ordered operation, a request with the neutral fallback on the client's timeout, or the frozen
//! `end`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::api::{CloseTabAnswer, CoreError, SnapshotReadGuard, UnsavedAnswer, WindowCursor};
use crate::app_state::{Sidebar, Tab, TabContent};
use crate::app_state_store::AppStateStore;
use crate::buffer_picker::BufInfo;
use crate::command::Command;
use crate::command_mru::CommandMru;
use crate::files::FileSearch;
use crate::ids::{SessionId, TabId};
use crate::input::{InputEvent, KeyEvent, MouseEvent, ScrollEvent};
use crate::layout::{LayoutIntent, SplitOrientation};
use crate::liveness::Liveness;
use crate::markdown::PreviewTheme;
use crate::mru::FileEntry;
use crate::nav_history::MenuRow;
use crate::open_channel::OpenWait;
use crate::pane_model::{EditInPlaceToggle, OtherSide, PaneId, PaneLayout, PaneOp};
use crate::pane_status::PaneStatus;
use crate::preview::asset::PreviewAsset;
use crate::render::{PreviewBody, TabFiles};
use crate::search::{SearchOptions, SearchSession};
use crate::shared::WakeFn;
use crate::terminal::{
    TerminalCommand, TerminalFrame, TerminalId, TerminalInfo, TerminalMouseEvent,
    TerminalScrollEvent, TerminalTarget,
};
#[cfg(doc)]
use crate::WolfCore;

/// The API both front-ends drive core through. See the module docs for the routes.
pub trait CoreApi {
    /// Reads the current render-state snapshot. Through a client: the replica's published
    /// snapshot. See [`WolfCore::read_snapshot`].
    #[must_use]
    fn read_snapshot(&self) -> SnapshotReadGuard;

    /// Forwards an input event to Neovim. Through a client: an operation. See
    /// [`WolfCore::send_input`].
    fn send_input(&self, event: InputEvent);

    /// Queues `event` stamped with `generation`. Through a client: an operation. See
    /// [`WolfCore::send_input_pinned`].
    fn send_input_pinned(&self, generation: u64, event: InputEvent);

    /// The restart generation. Through a client: the session state. See
    /// [`WolfCore::restart_generation`].
    #[must_use]
    fn restart_generation(&self) -> u64;

    /// Hands `wait` to the tab for the buffer showing `path`. Through a client: an operation,
    /// the wait held by the client and ended by the server's `wait_ended`. See
    /// [`WolfCore::wait_on`].
    fn wait_on(&self, path: &Path, wait: OpenWait);

    /// Shows `message` as an error. Through a client: an operation. See
    /// [`WolfCore::echo_error`].
    fn echo_error(&self, message: &str);

    /// Copies the visual selection. Through a client: a request. See
    /// [`WolfCore::copy_visual_selection`].
    #[must_use]
    fn copy_visual_selection(&self) -> Option<String>;

    /// Pastes `text`. Through a client: an operation. See [`WolfCore::paste`].
    fn paste(&self, text: String);

    /// Opens `path` at `line` and `col`. Through a client: an operation. See
    /// [`WolfCore::open_at`].
    fn open_at(&self, path: PathBuf, line: u64, col: u64);

    /// Reads `ignorecase`. Through a client: a request. See [`WolfCore::ignorecase`].
    #[must_use]
    fn ignorecase(&self) -> bool;

    /// Sets `background`. Through a client: an operation. See [`WolfCore::set_background`].
    fn set_background(&self, dark: bool);

    /// Lists the listed buffers. Through a client: a request. See [`WolfCore::list_buffers`].
    #[must_use]
    fn list_buffers(&self) -> Vec<BufInfo>;

    /// The body pushed for `source_bufnr`. Through a client: the replica's published snapshot.
    /// See [`WolfCore::preview_body`].
    #[must_use]
    fn preview_body(&self, source_bufnr: i64) -> Option<PreviewBody>;

    /// The preview page around that body, in `theme`. Through a client: the replica's published
    /// snapshot. See [`WolfCore::preview_page`].
    #[must_use]
    fn preview_page(&self, source_bufnr: i64, theme: PreviewTheme, root_style: &str) -> String;

    /// The image `uri` a preview in `win` asked for. Through a client: a request. See
    /// [`WolfCore::preview_asset`].
    #[must_use]
    fn preview_asset(&self, win: i64, uri: &str) -> Option<PreviewAsset>;

    /// Previews the active source in place. Through a client: a request. See
    /// [`WolfCore::open_preview`].
    #[must_use]
    fn open_preview(&self) -> i64;

    /// Asks whether Close Tab may close the tab. Through a client: a request. See
    /// [`WolfCore::request_close_tab`].
    #[must_use]
    fn request_close_tab(&self) -> CloseTabAnswer;

    /// Asks whether the tab holds a modified buffer. Through a client: a request. See
    /// [`WolfCore::request_unsaved`].
    #[must_use]
    fn request_unsaved(&self) -> UnsavedAnswer;

    /// Echoes the first modified buffer's refusal. Through a client: a request. See
    /// [`WolfCore::show_unsaved`].
    fn show_unsaved(&self) -> bool;

    /// Edits the active preview's source in place. Through a client: a request. See
    /// [`WolfCore::edit_source`].
    #[must_use]
    fn edit_source(&self) -> i64;

    /// Repoints preview window `win` at `path`. Through a client: a request. See
    /// [`WolfCore::preview_file`].
    #[must_use]
    fn preview_file(&self, win: i64, path: &str) -> i64;

    /// Previews buffer `bufnr` in `win`. Through a client: a request. See
    /// [`WolfCore::preview_buffer`].
    #[must_use]
    fn preview_buffer(&self, win: i64, bufnr: i64) -> i64;

    /// Previews the active file in another pane. Through a client: a request. See
    /// [`WolfCore::preview_in_other`].
    #[must_use]
    fn preview_in_other(&self, target_win: i64) -> i64;

    /// Edits the active preview's source in another pane. Through a client: a request. See
    /// [`WolfCore::edit_in_other`].
    #[must_use]
    fn edit_in_other(&self, target_win: i64) -> i64;

    /// Splits the whole tab with `path` on the left. Through a client: a request. See
    /// [`WolfCore::open_split_left`].
    #[must_use]
    fn open_split_left(&self, path: &Path) -> i64;

    /// Whether pane `win` can go Back. Through a client: the session state. See
    /// [`WolfCore::history_can_back`].
    #[must_use]
    fn history_can_back(&self, win: i64) -> bool;

    /// Whether pane `win` can go Forward. Through a client: the session state. See
    /// [`WolfCore::history_can_forward`].
    #[must_use]
    fn history_can_forward(&self, win: i64) -> bool;

    /// Moves pane `win` Back. Through a client: an operation. See [`WolfCore::history_back`].
    fn history_back(&self, win: i64);

    /// Moves pane `win` Forward. Through a client: an operation. See
    /// [`WolfCore::history_forward`].
    fn history_forward(&self, win: i64);

    /// Moves pane `win` to `index`. Through a client: an operation. See
    /// [`WolfCore::history_jump`].
    fn history_jump(&self, win: i64, index: usize);

    /// Pane `win`'s History-menu rows. Through a client: the session state. See
    /// [`WolfCore::history_entries`].
    #[must_use]
    fn history_entries(&self, win: i64) -> Vec<MenuRow>;

    /// The scroll of pane `win`'s preview entry of `source`. Through a client: the session
    /// state. See [`WolfCore::history_preview_scroll`].
    #[must_use]
    fn history_preview_scroll(&self, win: i64, source: &Path) -> Option<f64>;

    /// Whether the active buffer is Markdown. Through a client: the replica's published
    /// snapshot. See [`WolfCore::is_markdown_active`].
    #[must_use]
    fn is_markdown_active(&self) -> bool;

    /// Whether the active buffer is a preview. Through a client: the replica's published
    /// snapshot. See [`WolfCore::is_preview_active`].
    #[must_use]
    fn is_preview_active(&self) -> bool;

    /// Whether the active buffer is full width. Through a client: the replica's published
    /// snapshot. See [`WolfCore::is_full_width_active`].
    #[must_use]
    fn is_full_width_active(&self) -> bool;

    /// Whether window `win` is full width. Through a client: the replica's published snapshot.
    /// See [`WolfCore::full_width_for_win`].
    #[must_use]
    fn full_width_for_win(&self, win: i64) -> bool;

    /// Realizes a saved pane-split tree. Through a client: a request. See
    /// [`WolfCore::rebuild_layout`].
    #[must_use]
    fn rebuild_layout(&self, spec_json: &str) -> Vec<i64>;

    /// Window `win`'s cursor and top line. Through a client: the replica's published snapshot.
    /// See [`WolfCore::window_cursor`].
    #[must_use]
    fn window_cursor(&self, win: i64) -> Option<WindowCursor>;

    /// Switches `win` to `bufnr`. Through a client: an operation. See
    /// [`WolfCore::switch_buffer`].
    fn switch_buffer(&self, win: i64, bufnr: i64);

    /// Opens, focuses or hides the drawer. Through a client: a request. See
    /// [`WolfCore::toggle_terminal`].
    fn toggle_terminal(&self) -> bool;

    /// The drawer's terminal. Through a client: the session state. See
    /// [`WolfCore::drawer_terminal`].
    #[must_use]
    fn drawer_terminal(&self) -> Option<TerminalId>;

    /// Splits the active pane. Through a client: an operation. See [`WolfCore::split_pane`].
    fn split_pane(&self, orientation: SplitOrientation);

    /// Toggles the active buffer's full width. Through a client: an operation. See
    /// [`WolfCore::toggle_full_width`].
    fn toggle_full_width(&self);

    /// Drains the layout intents. Through a client: none, since the server's pane model takes
    /// every intent. See [`WolfCore::drain_intents`].
    #[must_use]
    fn drain_intents(&self) -> Vec<LayoutIntent>;

    /// Whether a layout intent waits. Through a client: `false`, as for
    /// [`drain_intents`](Self::drain_intents). See [`WolfCore::has_pending_intents`].
    #[must_use]
    fn has_pending_intents(&self) -> bool;

    /// Drains the commands. Through a client: the commands the server forwards. See
    /// [`WolfCore::drain_commands`].
    #[must_use]
    fn drain_commands(&self) -> Vec<Command>;

    /// Focuses window `win`. Through a client: an operation. See [`WolfCore::focus_win`].
    fn focus_win(&self, win: i64);

    /// Applies a saved view to `win`. Through a client: an operation. See
    /// [`WolfCore::set_window_cursor`].
    fn set_window_cursor(&self, win: i64, view: WindowCursor);

    /// Scrolls `win` to screen row `row`. Through a client: an operation. See
    /// [`WolfCore::scroll_to_row`].
    fn scroll_to_row(&self, win: i64, row: u64);

    /// Reports the tab's focus. Through a client: an operation. See
    /// [`WolfCore::set_ui_focus`].
    fn set_ui_focus(&self, gained: bool);

    /// Forwards a mouse event. Through a client: an operation. See [`WolfCore::send_mouse`].
    fn send_mouse(&self, ev: MouseEvent);

    /// Forwards a scroll event. Through a client: an operation. See [`WolfCore::send_scroll`].
    fn send_scroll(&self, ev: ScrollEvent);

    /// The recent files. Through a client: a request. See [`WolfCore::mru_recent`].
    #[must_use]
    fn mru_recent(&self) -> Vec<FileEntry>;

    /// The recent directories. Through a client: the client's own machine. See
    /// [`WolfCore::recent_dirs`].
    #[must_use]
    fn recent_dirs(&self) -> Vec<PathBuf>;

    /// Records `dir` as recent. Through a client: the client's own machine. See
    /// [`WolfCore::record_recent_dir`].
    fn record_recent_dir(&self, dir: &Path);

    /// The command-palette recency store. Through a client: the client's own machine. See
    /// [`WolfCore::command_mru`].
    #[must_use]
    fn command_mru(&self) -> CommandMru;

    /// Neovim's live working directory. Through a client: the replica's records. See
    /// [`WolfCore::live_cwd`].
    #[must_use]
    fn live_cwd(&self) -> Option<PathBuf>;

    /// The statusbar strings of the window drawing into `grid`. Through a client: the
    /// replica's published snapshot, a terminal pane named by its frame. See
    /// [`WolfCore::pane_status`].
    #[must_use]
    fn pane_status(&self, grid: u64) -> PaneStatus;

    /// `abs_path` as the statusbar shows it. Through a client: the replica's records. See
    /// [`WolfCore::display_path`].
    #[must_use]
    fn display_path(&self, abs_path: &str) -> String;

    /// Starts a file search. Through a client: an operation, then the updates its server streams
    /// (`specs/sessions.md#searches`). See [`WolfCore::start_file_search`].
    #[must_use]
    fn start_file_search(&self, wake: WakeFn) -> FileSearch;

    /// Starts a content search. Through a client: an operation, then the updates its server
    /// streams (`specs/sessions.md#searches`). See [`WolfCore::start_search`].
    #[must_use]
    fn start_search(&self, opts: SearchOptions, wake: WakeFn) -> SearchSession;

    /// Resizes the grid. Through a client: an operation. See [`WolfCore::resize`].
    fn resize(&self, cols: u16, rows: u16);

    /// Resizes grid `grid`. Through a client: an operation. See [`WolfCore::resize_grid`].
    fn resize_grid(&self, grid: u64, cols: u16, rows: u16);

    /// Starts a terminal and shows it in `target`. Through a client: a request. See
    /// [`WolfCore::open_terminal`].
    #[must_use]
    fn open_terminal(
        &self,
        target: TerminalTarget,
        command: Option<TerminalCommand>,
    ) -> Option<TerminalId>;

    /// Shows terminal `id` in `target`. Through a client: a request. See
    /// [`WolfCore::bind_terminal`].
    #[must_use]
    fn bind_terminal(&self, id: TerminalId, target: TerminalTarget) -> bool;

    /// Queues a bind of terminal `id`. Through a client: a request. See
    /// [`WolfCore::queue_bind_terminal`].
    #[must_use]
    fn queue_bind_terminal(&self, id: TerminalId, target: TerminalTarget) -> bool;

    /// Shows terminal `id` in the active pane. Through a client: a request. See
    /// [`WolfCore::show_terminal`].
    #[must_use]
    fn show_terminal(&self, id: TerminalId) -> bool;

    /// Renames terminal `id`. Through a client: a request. See [`WolfCore::rename_terminal`].
    #[must_use]
    fn rename_terminal(&self, id: TerminalId, name: &str) -> bool;

    /// Opens a new terminal in the current window. Through a client: an operation. See
    /// [`WolfCore::new_terminal`].
    fn new_terminal(&self);

    /// Every running terminal. Through a client: a request. See [`WolfCore::terminal_list`].
    #[must_use]
    fn terminal_list(&self) -> Vec<TerminalInfo>;

    /// Gives later terminals the ID of the session this core runs in. Through a client: nothing,
    /// since its terminals are its server's, unless the client owns its server, whose core then
    /// takes the ID. See [`WolfCore::set_session_id`].
    fn set_session_id(&self, id: SessionId);

    /// The ID this core's terminals carry. Through a client: its server's session, or the ID it
    /// gave a server it owns. See [`WolfCore::session_id`].
    #[must_use]
    fn session_id(&self) -> Option<SessionId>;

    /// Terminal `id`'s directory. Through a client: a request. See
    /// [`WolfCore::terminal_cwd`].
    #[must_use]
    fn terminal_cwd(&self, id: TerminalId) -> Option<PathBuf>;

    /// Terminal `id`'s latest frame. Through a client: the terminal frames the server sends.
    /// See [`WolfCore::terminal_frame`].
    #[must_use]
    fn terminal_frame(&self, id: TerminalId) -> Option<Arc<TerminalFrame>>;

    /// Sends a key to terminal `id`. Through a client: an operation. See
    /// [`WolfCore::terminal_key`].
    fn terminal_key(&self, id: TerminalId, key: KeyEvent);

    /// Sends text to terminal `id`. Through a client: an operation. See
    /// [`WolfCore::terminal_text`].
    fn terminal_text(&self, id: TerminalId, text: &str);

    /// Pastes into terminal `id`. Through a client: an operation. See
    /// [`WolfCore::terminal_paste`].
    fn terminal_paste(&self, id: TerminalId, text: &str);

    /// A mouse event over terminal `id`. Through a client: an operation. See
    /// [`WolfCore::terminal_mouse`].
    fn terminal_mouse(&self, id: TerminalId, event: TerminalMouseEvent);

    /// A wheel scroll over terminal `id`. Through a client: an operation. See
    /// [`WolfCore::terminal_scroll`].
    fn terminal_scroll(&self, id: TerminalId, event: TerminalScrollEvent);

    /// Scrolls terminal `id`'s scrollback to row `offset`. Through a client: an operation. See
    /// [`WolfCore::terminal_scroll_to`].
    fn terminal_scroll_to(&self, id: TerminalId, offset: u64);

    /// Terminal `id`'s pane gains or loses focus. Through a client: an operation. See
    /// [`WolfCore::terminal_focus`].
    fn terminal_focus(&self, id: TerminalId, gained: bool);

    /// Marks terminal `id` shown or not. Through a client: an operation. See
    /// [`WolfCore::set_terminal_shown`].
    fn set_terminal_shown(&self, id: TerminalId, shown: bool);

    /// Sizes terminal `id`. Through a client: an operation. See
    /// [`WolfCore::resize_terminal`].
    fn resize_terminal(&self, id: TerminalId, cols: u16, rows: u16, cell_w_px: u32, cell_h_px: u32);

    /// Hangs terminal `id` up. Through a client: an operation. See
    /// [`WolfCore::close_terminal`].
    fn close_terminal(&self, id: TerminalId);

    /// The running terminals. Through a client: the session state. See
    /// [`WolfCore::live_terminals`].
    #[must_use]
    fn live_terminals(&self) -> Vec<TerminalId>;

    /// Terminal `id`'s selected text. Through a client: a request. See
    /// [`WolfCore::terminal_selection_text`].
    #[must_use]
    fn terminal_selection_text(&self, id: TerminalId) -> Option<String>;

    /// Shuts the session down. Through a client: the frozen `end`, forced, which is `Ok` when
    /// the server has already gone. See [`WolfCore::shutdown`].
    ///
    /// # Errors
    ///
    /// As [`WolfCore::shutdown`].
    fn shutdown(self) -> Result<(), CoreError>
    where
        Self: Sized;

    /// Shuts down, killing Neovim so its swap files survive. Through a client: a request. See
    /// [`WolfCore::kill`].
    fn kill(self)
    where
        Self: Sized;

    /// Neovim's liveness. Through a client: the session state, and
    /// [`Dead`](Liveness::Dead) once the connection ended. See [`WolfCore::liveness`].
    #[must_use]
    fn liveness(&self) -> Liveness;

    /// The open-file mirror. Through a client: the replica's published snapshot. See
    /// [`WolfCore::open_files`].
    #[must_use]
    fn open_files(&self) -> Option<TabFiles>;

    /// Whether core restarts Neovim by itself. Through a client: a request. See
    /// [`WolfCore::may_auto_restart`].
    #[must_use]
    fn may_auto_restart(&self) -> bool;

    /// Restarts Neovim. Through a client: a request, whose error is
    /// [`SessionError::Remote`](crate::SessionError::Remote). See [`WolfCore::restart_nvim`].
    ///
    /// # Errors
    ///
    /// As [`WolfCore::restart_nvim`].
    fn restart_nvim(&self) -> Result<bool, CoreError>;

    /// Advances the pane model. Through a client: whether the layout it presents differs from
    /// what the last call saw. See [`WolfCore::sync_panes`].
    fn sync_panes(&self) -> bool;

    /// The pane layout. Through a client: the layout it presents,
    /// `specs/sessions.md#the-layout-echo`. See [`WolfCore::pane_layout`].
    #[must_use]
    fn pane_layout(&self) -> Arc<PaneLayout>;

    /// Applies a layout operation. Through a client: a request, which a resize does not wait for,
    /// and `SetArea` an operation while it drives. See [`WolfCore::pane_op`].
    fn pane_op(&self, op: PaneOp);

    /// Restores a saved tab. Through a client: a request. See [`WolfCore::restore_panes`].
    fn restore_panes(&self, content: &TabContent);

    /// Places `path` in a pane. Through a client: a request, the wait held by the client. See
    /// [`WolfCore::place_file`].
    fn place_file(&self, path: PathBuf, at: Option<(u64, u64)>, wait: Option<OpenWait>);

    /// The window another-pane commands bind into. Through a client: a request. See
    /// [`WolfCore::other_pane_window`].
    #[must_use]
    fn other_pane_window(&self, side: OtherSide) -> Option<i64>;

    /// Toggle Edit in Place. Through a client: a request, which the server's core answers by the
    /// setting of the machine it runs on. See [`WolfCore::toggle_edit_in_place`].
    fn toggle_edit_in_place(&self) -> EditInPlaceToggle;

    /// Whether Toggle Edit in Place's menu item is checked. Through a client: a request. See
    /// [`WolfCore::is_edit_in_place_active`].
    #[must_use]
    fn is_edit_in_place_active(&self) -> bool;

    /// Posts the tab to `store` under `id`. Through a client: a request, the client posting the
    /// session state's tab to `store` itself. See [`WolfCore::save_tab_to`].
    fn save_tab_to(&self, store: AppStateStore, id: TabId);

    /// Takes `tab` as the saved tab. Through a client: a request. See [`WolfCore::seed_tab`].
    fn seed_tab(&self, tab: Tab);

    /// Whether the tab has a folder. Through a client: a request. See
    /// [`WolfCore::set_has_folder`].
    fn set_has_folder(&self, has_folder: bool);

    /// The tab's sidebar. Through a client: a request. See [`WolfCore::set_sidebar`].
    fn set_sidebar(&self, sidebar: Sidebar);

    /// Records a preview's scroll. Through a client: an operation. See
    /// [`WolfCore::set_preview_scroll`].
    fn set_preview_scroll(&self, win: i64, scroll: f64);

    /// Captures every pane's view. Through a client: a request. See
    /// [`WolfCore::capture_views`].
    fn capture_views(&self);

    /// Holds pane `pane`'s view. Through a client: an operation. See [`WolfCore::hold_view`].
    fn hold_view(&self, pane: PaneId, held: bool);

    /// The tab last posted. Through a client: the session state. See
    /// [`WolfCore::saved_tab`].
    #[must_use]
    fn saved_tab(&self) -> Option<Tab>;
}

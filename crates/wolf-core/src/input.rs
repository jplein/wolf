//! Abstract input events (front-end -> core) and their translation into Neovim
//! input notation and RPC.
//!
//! Front-ends speak in toolkit-neutral [`InputEvent`]s; this module turns them
//! into Neovim's keystroke notation (`<Esc>`, `<C-w>`, `<CR>`, ...) and the
//! corresponding generic msgpack-RPC calls (`nvim_input`, `nvim_input_mouse`,
//! `nvim_ui_try_resize`, `nvim_ui_set_focus`, `nvim_command` for fixed Ex
//! commands, and `nvim_exec_lua` calls into init.lua helpers, which take every
//! path).

use std::future::Future;
use std::path::{Path, PathBuf};

use nvim_rs::{compat::tokio::Compat, error::CallError, Neovim};
use rmpv::Value;
use tokio::process::ChildStdin;

use crate::layout::SplitOrientation;
use crate::lua_helper::LuaHelper;
use crate::markdown::hit::{self, Target};
use crate::markdown::pager::{self, PagerView};
use crate::markdown::slice::{self, SliceRequest};
use crate::nav_history::NavTarget;
use crate::render::SharedSnapshot;
use crate::terminal::{TerminalId, TerminalTarget};

/// The Neovim handle type used throughout core (generic untyped RPC only).
pub(crate) type Nvim = Neovim<Compat<ChildStdin>>;

/// What one untyped RPC call returns: Neovim's answer, an error answer from Neovim, or a
/// transport failure.
pub(crate) type CallResult = Result<Result<Value, Value>, Box<CallError>>;

/// Issues one untyped RPC request. Every RPC an [`InputEvent`] issues goes through it.
///
/// [`Nvim`] implements it as a plain `Neovim::call`. The input pump implements it with a driver
/// that keeps taking input while a call waits, so that a key can answer a Neovim prompt the call
/// itself raised. Named `request`, not `call`, because the inherent `Neovim::call` would shadow
/// it.
pub(crate) trait Rpc {
    /// Sends `method` with `args`, and resolves to Neovim's answer.
    fn request(
        &mut self,
        method: &str,
        args: Vec<Value>,
    ) -> impl Future<Output = CallResult> + Send;
}

impl Rpc for Nvim {
    fn request(
        &mut self,
        method: &str,
        args: Vec<Value>,
    ) -> impl Future<Output = CallResult> + Send {
        self.call(method, args)
    }
}

/// A logical key, independent of any platform key-code scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Key {
    /// A printable character.
    Char(char),
    /// The Enter / Return key.
    Enter,
    /// The Escape key.
    Esc,
    /// The Tab key.
    Tab,
    /// The Backspace key.
    Backspace,
    /// The Delete (forward-delete) key.
    Delete,
    /// The Left arrow.
    Left,
    /// The Right arrow.
    Right,
    /// The Up arrow.
    Up,
    /// The Down arrow.
    Down,
    /// The Home key.
    Home,
    /// The End key.
    End,
    /// The Page Up key.
    PageUp,
    /// The Page Down key.
    PageDown,
    /// A function key `F1`..=`F12` (and beyond), carrying its number.
    F(u8),
    /// The Insert key.
    Insert,
}

/// A key press with its active modifiers.
///
/// Shift contract: for a [`Key::Char`], the front-end is expected to deliver the
/// already-shifted glyph in the char (e.g. `'A'`, `'!'`) and leave `shift =
/// false`. The `S-` notation prefix is only meaningful for, and only applied to,
/// named keys (`<S-Tab>`, `<S-F1>`, `<S-Left>`, ...), so `shift` is ignored when
/// `key` is a `Key::Char`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeyEvent {
    /// The base key.
    pub key: Key,
    /// Control modifier.
    pub ctrl: bool,
    /// Shift modifier. For [`Key::Char`] this is ignored (deliver the shifted
    /// glyph in the char instead); it only applies to named keys.
    pub shift: bool,
    /// Alt / Option modifier.
    pub alt: bool,
    /// Meta / Command / Super modifier.
    pub meta: bool,
}

/// A mouse button for [`MouseEvent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MouseButton {
    /// Left button.
    Left,
    /// Right button.
    Right,
    /// Middle button.
    Middle,
}

/// The kind of mouse action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MouseAction {
    /// Button pressed.
    Press,
    /// Button released.
    Release,
    /// Pointer dragged with a button held.
    Drag,
}

/// A mouse event at a grid cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MouseEvent {
    /// Which button.
    pub button: MouseButton,
    /// Press / release / drag.
    pub action: MouseAction,
    /// Target grid id. Under `ext_multigrid` this must be the pane's WINDOW grid
    /// (`>= 2`) with GRID-LOCAL [`row`](Self::row)/[`col`](Self::col); grid 0 is
    /// the global/default grid.
    pub grid: u64,
    /// Grid row (grid-local under multigrid).
    pub row: u32,
    /// Grid column (grid-local under multigrid).
    pub col: u32,
    /// Control modifier.
    pub ctrl: bool,
    /// Shift modifier.
    pub shift: bool,
    /// Alt modifier.
    pub alt: bool,
}

/// A scroll direction for [`ScrollEvent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScrollDirection {
    /// Scroll up.
    Up,
    /// Scroll down.
    Down,
    /// Scroll left.
    Left,
    /// Scroll right.
    Right,
}

/// A scroll-wheel event at a grid cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScrollEvent {
    /// Scroll direction.
    pub direction: ScrollDirection,
    /// Target grid id. Under `ext_multigrid` this must be the pane's WINDOW grid
    /// (`>= 2`) with GRID-LOCAL [`row`](Self::row)/[`col`](Self::col); grid 0 is
    /// the global/default grid.
    pub grid: u64,
    /// Grid row of the pointer (grid-local under multigrid).
    pub row: u32,
    /// Grid column of the pointer (grid-local under multigrid).
    pub col: u32,
}

/// An abstract input event from a front-end.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum InputEvent {
    /// A key press.
    Key(KeyEvent),
    /// A mouse button event.
    Mouse(MouseEvent),
    /// A scroll-wheel event.
    Scroll(ScrollEvent),
    /// A grid resize request (in cells).
    Resize {
        /// New column count.
        cols: u16,
        /// New row count.
        rows: u16,
    },
    /// A per-grid resize request (in cells) for a specific window grid, after which the
    /// init.lua `wolf_recount_scroll_rows` helper counts the window's rows at its new width.
    ResizeGrid {
        /// Target grid id.
        grid: u64,
        /// New column count.
        cols: u16,
        /// New row count.
        rows: u16,
    },
    /// Focus a specific Neovim window (delegated to `nvim_set_current_win`).
    ///
    /// The shell uses this both for click-to-focus and for resolving a
    /// [`crate::layout::LayoutIntent::FocusDir`] into a concrete window.
    FocusWin {
        /// The target Neovim window handle.
        win: i64,
    },
    /// Open a file (delegated to `:edit` through the init.lua `wolf_path_cmd`
    /// helper).
    Open {
        /// Path to open.
        path: PathBuf,
    },
    /// Open a file AND jump the cursor to a specific line/column (delegated to
    /// `:edit` through `wolf_path_cmd`, then `nvim_win_set_cursor`).
    ///
    /// Used by the sidebar search panel when a matching line is clicked. `line`
    /// is 1-based (ripgrep's `line_number`, the same convention nvim's cursor
    /// line uses); `col` is a 0-based BYTE offset (ripgrep's first-submatch
    /// start, the same convention `nvim_win_set_cursor`'s column uses). Neovim
    /// clamps an out-of-range line/column to the buffer, so a stale match never
    /// errors.
    OpenAt {
        /// Path to open.
        path: PathBuf,
        /// 1-based line number to place the cursor on.
        line: u64,
        /// 0-based byte column to place the cursor on.
        col: u64,
    },
    /// Save the current buffer (delegated to Neovim's `write`).
    Save,
    /// Save the current buffer to a new path (delegated to `:saveas` through
    /// `wolf_path_cmd`).
    SaveAs {
        /// Destination path.
        path: PathBuf,
        /// Whether to apply the FORCING `saveas!` rather than plain `saveas`.
        ///
        /// `true` is for a caller whose OWN dialog has already confirmed the
        /// overwrite — a native save panel asks the question and then expects the
        /// write to happen. `false` applies plain `saveas`, which fails
        /// `E13: File exists` on a path that is already on disk: the write does
        /// not happen and the error shows only as a message toast, so a
        /// confirming caller that passes `false` loses the write.
        force: bool,
    },
    /// Save buffer `buf` to a new path, as [`SaveAs`](InputEvent::SaveAs) saves the current one
    /// (delegated to `:saveas` through `wolf_buf_path_cmd`, which leaves the current window and
    /// buffer as they were).
    ///
    /// A restart renumbers buffers, so the input pump refuses one stamped with a restart
    /// generation other than the current one: it writes nothing, and the message toast shows
    /// [`SAVE_AS_AFTER_RESTART`](crate::SAVE_AS_AFTER_RESTART). A front-end that pins `buf` sends
    /// it through [`WolfCore::send_input_pinned`](crate::WolfCore::send_input_pinned).
    SaveBufferAs {
        /// The buffer to write; `0` is the current one, as in Neovim's API.
        buf: i64,
        /// Destination path.
        path: PathBuf,
        /// Whether to apply the forcing `saveas!`, as for [`SaveAs`](InputEvent::SaveAs).
        force: bool,
    },
    /// Change the tab's working directory (delegated to `:tcd`, the tab-local cwd,
    /// through `wolf_path_cmd`).
    ///
    /// `:tcd` fires `DirChanged`, so the `wolf_cwd` and `wolf_tab_cwd` tracking and
    /// the `getcwd()`/MRU/picker rooting follow the change.
    Chdir {
        /// The directory to change to.
        path: PathBuf,
    },
    /// Close Pane: close the current split, i.e. the pane (delegated to the init.lua
    /// `wolf_close_pane` helper). The drawer, or a pane that is not the tab's last, closes as
    /// `<C-w>c` closes it; the tab's last pane, the drawer not counting, takes `:q`'s path,
    /// which refuses unsaved changes or notifies `close_tab`.
    ClosePane,
    /// Split the current window (delegated to the init.lua `wolf_split_pane` helper). The
    /// helper decides by the current window: a terminal placeholder asks core's terminal
    /// router for a new session, and the drawer's is refused there; any other window takes
    /// `wolf_do_split`, the `<C-w>s` / `<C-w>v` path.
    SplitPane {
        /// [`Horizontal`](SplitOrientation::Horizontal) stacks the panes, as `:split`;
        /// [`Vertical`](SplitOrientation::Vertical) puts them side by side, as `:vsplit`.
        orientation: SplitOrientation,
    },
    /// Open a new empty buffer in the current window and name it the next free
    /// `Untitled N.md` (delegated to the init.lua `wolf_new_untitled` helper,
    /// which runs `:enew` then names + markdown-types the buffer).
    NewBuffer,
    /// Paste text into the active document (delegated to `nvim_paste`).
    Paste {
        /// The text to paste.
        text: String,
    },
    /// Switch a window to a buffer (delegated to the init.lua
    /// `wolf_switch_buffer` helper, which does a window-scoped
    /// `nvim_win_set_buf` plus per-pane view restoration).
    SwitchBuffer {
        /// The target Neovim window handle.
        win: i64,
        /// The buffer handle to switch that window to.
        bufnr: i64,
    },
    /// Apply a saved cursor and top line to window `win` (delegated to the init.lua
    /// `wolf_set_window_cursor` helper, which clamps them as the layout rebuild does and does
    /// nothing for an invalid window). Sent by [`crate::WolfCore::set_window_cursor`], so it
    /// lands behind every resize and key queued before it.
    SetWindowCursor {
        /// The target Neovim window handle.
        win: i64,
        /// The cursor and top line to apply.
        view: crate::WindowCursor,
    },
    /// Scroll window `win` so that screen row `row` of its document, 0-based and counted as
    /// [`Snapshot::scroll_rows`](crate::Snapshot::scroll_rows) counts it, is its first visible
    /// row (delegated to the init.lua `wolf_scroll_to_row` helper, which scrolls by Neovim's own
    /// `<C-e>` and `<C-y>`, so the cursor moves as a scroll moves it, and does nothing for an
    /// invalid or floating window). Sent by [`crate::WolfCore::scroll_to_row`].
    ScrollToRow {
        /// The target Neovim window handle.
        win: i64,
        /// The screen row of the document to show first.
        row: u64,
    },
    /// Set the global `background` option (delegated to `:set background=…`).
    ///
    /// Both front-ends push the resolved appearance at launch and, in
    /// `auto` mode, live when the OS toggles. `:set background=…` fires the
    /// `OptionSet` → `wolf_theme` path, and the `ColorScheme` one when it re-sources a
    /// named colorscheme, so the grid, the titlebar, the toast and an open preview follow
    /// automatically.
    /// Enqueued on the ordered input channel so it never races ahead of or behind
    /// pending input.
    SetBackground {
        /// `true` selects `background=dark`, `false` selects `background=light`.
        dark: bool,
    },
    /// Open, focus or hide the terminal drawer on terminal `id` (delegated to the init.lua
    /// `wolf_toggle_terminal` helper, which shows the terminal's placeholder in a bottom
    /// split, makes that split current when it shows it and another window is current, or
    /// closes it when it shows it and is current). Sent by
    /// [`crate::WolfCore::toggle_terminal`], which picks or starts the terminal first.
    ToggleTerminal {
        /// The drawer's terminal.
        id: TerminalId,
    },
    /// Show running session `id` in `target` (delegated to the init.lua
    /// `wolf_terminal_bind` helper). Sent by [`crate::WolfCore::queue_bind_terminal`] and
    /// [`crate::WolfCore::show_terminal`], so it lands behind every input queued before it.
    BindTerminal {
        /// The session to show.
        id: TerminalId,
        /// Where its placeholder goes.
        target: TerminalTarget,
    },
    /// Open a new terminal of the user's shell in Neovim's current window, as a typed
    /// `:terminal` does (delegated to the init.lua `wolf_open_terminal` helper, whose
    /// `wolf_terminal_open` notification has core start the terminal in the tab's cwd
    /// and bind it there). Sent by [`crate::WolfCore::new_terminal`].
    NewTerminal,
    /// Toggle the active buffer's content width between the default column cap
    /// (`PaneContainerView.maxGridCols` on macOS, `editor_inset::MAX_GRID_COLS` on GTK)
    /// and full pane width (delegated to the init.lua `wolf_toggle_full_width` helper,
    /// which flips `b:wolf_full_width` on the effective buffer — the SOURCE buffer
    /// when the active pane is a preview scratch — and re-emits the current-file /
    /// per-window full-width / previews notifications).
    ToggleFullWidth,
    /// Forward the OS window/app focus state to the captive Neovim UI via
    /// `nvim_ui_set_focus`, so `FocusGained` / `FocusLost` fire in the running
    /// app. `true` reports focus GAINED (→ nvim `FocusGained`, which the init.lua
    /// `WolfAutoRead` augroup rides to run `:checktime` and reload an
    /// externally-changed unmodified buffer); `false` reports focus LOST (→
    /// `FocusLost`). nvim fires the autocmd on every call, with no de-duplication,
    /// so a front-end sends each edge once: a loss when the tab loses focus and a
    /// gain when it regains it. Enqueued on the ordered input channel so it never
    /// races pending input.
    SetUiFocus {
        /// `true` = focus gained (`FocusGained`), `false` = focus lost (`FocusLost`).
        gained: bool,
    },
    /// Register wait `id` on the buffer showing `path` (delegated to the init.lua
    /// `wolf_wait_register` helper). Sent by [`crate::WolfCore::wait_on`].
    RegisterWait {
        /// The file the wait is for, as it was opened.
        path: PathBuf,
        /// The wait's id in the core's registry.
        id: u64,
    },
    /// Show `message` in the message toast as an error and keep it in `:messages`, through
    /// `nvim_echo` with the `ErrorMsg` highlight. Sent by [`crate::WolfCore::echo_error`].
    EchoError {
        /// The text to show.
        message: String,
    },
    /// Show `message` in the message toast as an ordinary message and keep it in `:messages`,
    /// through `nvim_echo` with no highlight. Sent by
    /// [`crate::WolfCore::toggle_edit_in_place`].
    Echo {
        /// The text to show.
        message: String,
    },
    /// Give Neovim `wins`, the windows of the panes that edit in place, through the init.lua
    /// `wolf_set_in_place` helper, which replaces the list it held. Core's own: sent by
    /// [`crate::WolfCore`] each time it brings its pane layout up to date, when the in-place
    /// windows or the model's restart generation differ from what it last sent.
    SetInPlace {
        /// The windows' handles.
        wins: Vec<i64>,
    },
    /// The view the page of edit-in-place or preview window `win` answers, which a front-end
    /// forwards unread. When the input pump reaches it, core gives Neovim a view that names an
    /// edit-in-place window's frame, for the remapped scroll commands, and asks it for the slice
    /// the view covers, as specs/edit-in-place.md#the-slice says, and gives Neovim a preview
    /// window's view as positions of its scratch, as specs/preview-navigation.md#the-view says. A
    /// run of them for one window reaches Neovim as its last. [`crate::markdown::slice`] and
    /// [`crate::markdown::pager`] read it.
    PageView {
        /// The window the page shows.
        win: i64,
        /// The page's view, as `view()` answered it.
        view: String,
    },
    /// What the page of preview or edit-in-place window `win` answers to core's question about
    /// its raw-markup blocks, which a front-end forwards unread. It is not typing and never
    /// reaches Neovim: when the input pump reaches it, the preview renderer checks it against the
    /// question in the published snapshot and holds the text it brings, as
    /// specs/raw-markup-text.md#what-core-takes says.
    RawText {
        /// The window the page shows.
        win: i64,
        /// The page's answer, as `read(q, v)` answered it.
        answer: String,
    },
    /// A mouse event over the page of edit-in-place window `win`, with what the page's
    /// `hit(x, y)` answers is under the pointer, which a front-end forwards unread. It is typing,
    /// so a restart drops it and a session counts it as input. When the input pump reaches it,
    /// core resolves `hit` against the window's frame: a gesture pressed on a cell goes to Neovim
    /// as a mouse event on the window's grid, and a click on rendered text moves the window's
    /// cursor, as specs/edit-in-place.md#clicks says. [`crate::markdown::hit`] reads it.
    PageMouse {
        /// The window the page edits in place.
        win: i64,
        /// What the page answered is under the pointer, as `hit(x, y)` answered it.
        hit: String,
        /// Which button.
        button: MouseButton,
        /// Press, drag or release.
        action: MouseAction,
        /// The front-end's count of the press's clicks: `2` for a double click.
        clicks: u32,
        /// Control modifier.
        ctrl: bool,
        /// Shift modifier.
        shift: bool,
        /// Alt modifier, Option on macOS.
        alt: bool,
    },
}

impl InputEvent {
    /// Whether this event is Neovim input that DISMISSES a showing message toast
    /// that is not a prompt, dropping a stashed confirm too: a
    /// [`Key`](InputEvent::Key), [`Mouse`](InputEvent::Mouse),
    /// [`PageMouse`](InputEvent::PageMouse), [`Scroll`](InputEvent::Scroll) or
    /// [`ScrollToRow`](InputEvent::ScrollToRow).
    ///
    /// A scroll IS dismissing here; the scroll-over-toast exemption is realized
    /// entirely in the front-end (it simply never forwards that wheel gesture, so
    /// no `Scroll` reaches core). A [`ToggleTerminal`](InputEvent::ToggleTerminal),
    /// a [`FocusWin`](InputEvent::FocusWin) into a terminal pane and input to a
    /// terminal session dismiss too, through `Snapshot::dismiss_toast`, which keeps
    /// a stashed confirm: the pump's `enters_terminal` and the terminal registry
    /// apply them.
    #[must_use]
    pub fn is_toast_dismissing(&self) -> bool {
        let pointer = matches!(self, InputEvent::Mouse(_) | InputEvent::PageMouse { .. });
        pointer
            || matches!(
                self,
                InputEvent::Key(_) | InputEvent::Scroll(_) | InputEvent::ScrollToRow { .. }
            )
    }

    /// Whether this event is user typing: a [`Key`](InputEvent::Key),
    /// [`Paste`](InputEvent::Paste), [`Mouse`](InputEvent::Mouse),
    /// [`Scroll`](InputEvent::Scroll), [`ScrollToRow`](InputEvent::ScrollToRow) or
    /// [`PageMouse`](InputEvent::PageMouse). Every other variant is state.
    ///
    /// The input pump drops typing enqueued before a restart's handle swap, so a
    /// half-typed Ex command never reaches the fresh nvim as normal-mode keys;
    /// state still applies, but for a refused [`SaveBufferAs`](InputEvent::SaveBufferAs).
    /// The match is exhaustive on purpose: a new variant does not compile until it is
    /// classified.
    pub(crate) fn is_typing(&self) -> bool {
        match self {
            InputEvent::Key(_)
            | InputEvent::Paste { .. }
            | InputEvent::Mouse(_)
            | InputEvent::Scroll(_)
            | InputEvent::ScrollToRow { .. }
            | InputEvent::PageMouse { .. } => true,
            InputEvent::Resize { .. }
            | InputEvent::ResizeGrid { .. }
            | InputEvent::FocusWin { .. }
            | InputEvent::Open { .. }
            | InputEvent::OpenAt { .. }
            | InputEvent::Save
            | InputEvent::SaveAs { .. }
            | InputEvent::SaveBufferAs { .. }
            | InputEvent::Chdir { .. }
            | InputEvent::ClosePane
            | InputEvent::SplitPane { .. }
            | InputEvent::NewBuffer
            | InputEvent::SwitchBuffer { .. }
            | InputEvent::SetWindowCursor { .. }
            | InputEvent::SetBackground { .. }
            | InputEvent::ToggleTerminal { .. }
            | InputEvent::BindTerminal { .. }
            | InputEvent::NewTerminal
            | InputEvent::ToggleFullWidth
            | InputEvent::SetUiFocus { .. }
            | InputEvent::RegisterWait { .. }
            | InputEvent::EchoError { .. }
            | InputEvent::Echo { .. }
            | InputEvent::SetInPlace { .. }
            | InputEvent::PageView { .. }
            | InputEvent::RawText { .. } => false,
        }
    }

    /// Whether Neovim takes this event through a fast API call (`nvim_input`,
    /// `nvim_input_mouse`): a [`Key`](InputEvent::Key), [`Mouse`](InputEvent::Mouse) or
    /// [`Scroll`](InputEvent::Scroll). Neovim runs such a call on arrival, even while it waits on
    /// a keystroke inside another request, so the input pump may send it past a call that waits.
    ///
    /// [`Paste`](InputEvent::Paste) and [`ScrollToRow`](InputEvent::ScrollToRow) are typing but
    /// not fast: `nvim_paste` and `nvim_exec_lua` wait their turn. Nor is a
    /// [`PageMouse`](InputEvent::PageMouse), which core resolves against the snapshot and may
    /// answer with a helper call. The match is exhaustive for the same reason as
    /// [`is_typing`](Self::is_typing)'s.
    pub(crate) fn is_fast_input(&self) -> bool {
        match self {
            InputEvent::Key(_) | InputEvent::Mouse(_) | InputEvent::Scroll(_) => true,
            InputEvent::Paste { .. }
            | InputEvent::ScrollToRow { .. }
            | InputEvent::PageMouse { .. }
            | InputEvent::Resize { .. }
            | InputEvent::ResizeGrid { .. }
            | InputEvent::FocusWin { .. }
            | InputEvent::Open { .. }
            | InputEvent::OpenAt { .. }
            | InputEvent::Save
            | InputEvent::SaveAs { .. }
            | InputEvent::SaveBufferAs { .. }
            | InputEvent::Chdir { .. }
            | InputEvent::ClosePane
            | InputEvent::SplitPane { .. }
            | InputEvent::NewBuffer
            | InputEvent::SwitchBuffer { .. }
            | InputEvent::SetWindowCursor { .. }
            | InputEvent::SetBackground { .. }
            | InputEvent::ToggleTerminal { .. }
            | InputEvent::BindTerminal { .. }
            | InputEvent::NewTerminal
            | InputEvent::ToggleFullWidth
            | InputEvent::SetUiFocus { .. }
            | InputEvent::RegisterWait { .. }
            | InputEvent::EchoError { .. }
            | InputEvent::Echo { .. }
            | InputEvent::SetInPlace { .. }
            | InputEvent::PageView { .. }
            | InputEvent::RawText { .. } => false,
        }
    }
}

/// Translates a [`KeyEvent`] into Neovim keystroke notation.
///
/// Modifier order is `C-`, `S-`, `A-`, `D-` (Ctrl, Shift, Alt, Meta). Special
/// keys map to their angle-bracket names (`<CR>`, `<Esc>`, `<Tab>`, `<BS>`,
/// arrows, etc.). A bare printable character with no modifiers maps to itself,
/// except `<` which becomes `<lt>` (since `<` is special in nvim notation).
///
/// Shift contract: for a [`Key::Char`], deliver the shifted glyph in the char
/// and leave `shift = false`; the `S-` prefix is NOT emitted for printable
/// characters (it is not meaningful — Neovim expects the already-shifted glyph).
/// The `S-` prefix is only applied to named keys (`<S-Tab>`, `<S-F1>`,
/// `<S-Left>`, ...), where it is meaningful.
#[must_use]
pub fn key_to_notation(ev: &KeyEvent) -> String {
    let base = key_base(ev.key);
    let is_char = matches!(ev.key, Key::Char(_));
    // `S-` is only meaningful for named keys; for a printable char the shift
    // state is assumed to be already reflected in the char itself.
    let shift = ev.shift && !is_char;
    let has_mods = ev.ctrl || shift || ev.alt || ev.meta;

    // A printable char with no *effective* modifiers: emit it directly (with `<`
    // escaped). Shift alone on a char is not an effective modifier here.
    if !has_mods {
        if let Key::Char(c) = ev.key {
            if c == '<' {
                return "<lt>".to_string();
            }
            return c.to_string();
        }
    }

    let mut inner = String::new();
    if ev.ctrl {
        inner.push_str("C-");
    }
    if shift {
        inner.push_str("S-");
    }
    if ev.alt {
        inner.push_str("A-");
    }
    if ev.meta {
        inner.push_str("D-");
    }
    inner.push_str(&base);
    format!("<{inner}>")
}

/// Applies a batch of input events in order, fusing a run of consecutive
/// [`InputEvent::Key`] events into a single `nvim_input` call.
///
/// Fusing matters for determinism: a burst of keystrokes delivered as one
/// `nvim_input` produces a single redraw `flush`, so a caller that sends several
/// keys and then waits for one flush observes the settled frame. Non-key events
/// (mouse, scroll, resize, open/save) are applied individually, in order. Errors
/// are logged, not propagated, matching the fire-and-forget input contract.
///
/// Every call goes through `nvim`'s [`Rpc::request`], so the input pump's driver
/// sees each one and can keep taking input while it waits.
///
/// Returns whether every call came back `Ok`, which means nvim answered them all: a call nvim
/// answers with an error is reported, logged and its Ex error echoed, and still counts as
/// answered. Only a transport failure (`SendError`, `InternalReceiveError`, `DecodeError`) is an
/// `Err`. It also returns whether Neovim took the batch's [`FocusWin`](InputEvent::FocusWin),
/// when it holds one.
pub(crate) async fn apply_batch(
    nvim: &mut impl Rpc,
    snapshot: &SharedSnapshot,
    gesture: &mut PageGesture,
    events: &[InputEvent],
) -> BatchOutcome {
    let mut pending_keys = String::new();
    let mut outcome = BatchOutcome {
        answered: true,
        focus: None,
    };

    async fn flush_keys(nvim: &mut impl Rpc, keys: &mut String) -> bool {
        if keys.is_empty() {
            return true;
        }
        let notation = std::mem::take(keys);
        if let Err(e) = nvim_input(nvim, notation).await {
            tracing::warn!("nvim_input failed: {e}");
            return false;
        }
        true
    }

    for event in events {
        match event {
            InputEvent::Key(ev) => pending_keys.push_str(&key_to_notation(ev)),
            InputEvent::FocusWin { win } => {
                outcome.answered &= flush_keys(nvim, &mut pending_keys).await;
                match set_current_win(nvim, *win).await {
                    Ok(accepted) => outcome.focus = Some(accepted),
                    Err(e) => {
                        tracing::warn!("input apply failed: {e}");
                        outcome.answered = false;
                        outcome.focus = Some(false);
                    }
                }
            }
            other => {
                outcome.answered &= flush_keys(nvim, &mut pending_keys).await;
                if let Err(e) = apply(nvim, snapshot, gesture, other).await {
                    tracing::warn!("input apply failed: {e}");
                    outcome.answered = false;
                }
            }
        }
    }
    outcome.answered &= flush_keys(nvim, &mut pending_keys).await;
    outcome
}

/// What [`apply_batch`] answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BatchOutcome {
    /// Whether nvim answered every call.
    pub(crate) answered: bool,
    /// Whether Neovim took the batch's `FocusWin`: `None` for a batch with none, and `false` for
    /// an error answer or a call that got no answer. A batch holds at most one event that is not
    /// fast input, so at most one `FocusWin`.
    pub(crate) focus: Option<bool>,
}

/// Makes `win` Neovim's current window, and answers whether Neovim did: an error answer, such as
/// `E11` in the command-line window, is reported as [`send`] reports one and answers `false`.
async fn set_current_win(nvim: &mut impl Rpc, win: i64) -> Result<bool, Box<CallError>> {
    // Generic RPC accepts a plain i64 as the Window handle, the form the redraw stream decodes
    // handles into (see `crate::redraw::decode::ext_handle`).
    let method = "nvim_set_current_win";
    match nvim.request(method, vec![Value::from(win)]).await? {
        Ok(_) => Ok(true),
        Err(err) => {
            report(nvim, method, &err).await?;
            Ok(false)
        }
    }
}

/// Applies an input event by issuing the appropriate generic RPC to Neovim.
///
/// All calls go through untyped RPC ([`Rpc::request`]) so we are insulated from
/// nvim-rs's older typed wrappers. Resize is forwarded via `nvim_ui_try_resize`;
/// the authoritative grid size is whatever the resulting `grid_resize` carries,
/// so we never resize the local grid here. A [`PageView`](InputEvent::PageView) and a
/// [`PageMouse`](InputEvent::PageMouse) are resolved against `snapshot` as it stands when the
/// event is applied, and a `PageMouse` against `gesture` too.
pub(crate) async fn apply(
    nvim: &mut impl Rpc,
    snapshot: &SharedSnapshot,
    gesture: &mut PageGesture,
    event: &InputEvent,
) -> Result<(), Box<CallError>> {
    match event {
        // Key translation lives in exactly one place — `nvim_input` — shared with
        // the batched live input path (`apply_batch`/`flush_keys`).
        InputEvent::Key(ev) => nvim_input(nvim, key_to_notation(ev)).await,
        InputEvent::Mouse(ev) => apply_mouse(nvim, ev).await,
        InputEvent::Scroll(ev) => apply_scroll(nvim, ev).await,
        InputEvent::Resize { cols, rows } => {
            send(
                nvim,
                "nvim_ui_try_resize",
                vec![Value::from(*cols), Value::from(*rows)],
            )
            .await
        }
        InputEvent::ResizeGrid { grid, cols, rows } => resize_grid(nvim, *grid, *cols, *rows).await,
        InputEvent::FocusWin { win } => set_current_win(nvim, *win).await.map(|_| ()),
        InputEvent::Open { path } => path_command(nvim, "edit", path, false).await,
        InputEvent::OpenAt { path, line, col } => open_at(nvim, path, *line, *col).await,
        InputEvent::Save => command(nvim, "write").await,
        InputEvent::SaveAs { path, force } => path_command(nvim, "saveas", path, *force).await,
        InputEvent::SaveBufferAs { buf, path, force } => {
            buf_path_command(nvim, *buf, "saveas", path, *force).await
        }
        InputEvent::Chdir { path } => {
            path_command(nvim, "tcd", path, false).await?;
            // Re-homes the untouched anonymous buffer into the new cwd; a no-op for real files.
            name_untitled_current(nvim).await
        }
        InputEvent::ClosePane => close_pane(nvim).await,
        InputEvent::SplitPane { orientation } => split_pane(nvim, *orientation).await,
        InputEvent::NewBuffer => new_untitled(nvim).await,
        InputEvent::Paste { text } => nvim_paste(nvim, text).await,
        InputEvent::SwitchBuffer { win, bufnr } => switch_buffer(nvim, *win, *bufnr).await,
        InputEvent::SetWindowCursor { win, view } => set_window_cursor(nvim, *win, *view).await,
        InputEvent::ScrollToRow { win, row } => scroll_to_row(nvim, *win, *row).await,
        InputEvent::SetBackground { dark } => {
            let cmd = if *dark {
                "set background=dark"
            } else {
                "set background=light"
            };
            command(nvim, cmd).await
        }
        InputEvent::ToggleTerminal { id } => toggle_terminal(nvim, *id).await,
        InputEvent::BindTerminal { id, target } => bind_terminal(nvim, *id, *target).await,
        InputEvent::NewTerminal => new_terminal(nvim).await,
        InputEvent::ToggleFullWidth => toggle_full_width(nvim).await,
        InputEvent::SetUiFocus { gained } => set_ui_focus(nvim, *gained).await,
        InputEvent::RegisterWait { path, id } => register_wait(nvim, path, *id).await,
        InputEvent::EchoError { message } => echo_error(nvim, message).await,
        InputEvent::Echo { message } => echo(nvim, vec![Value::from(message.as_str())]).await,
        InputEvent::SetInPlace { wins } => set_in_place(nvim, wins).await,
        InputEvent::PageView { win, view } => {
            let (held, request, paged) = {
                let snapshot = snapshot.read();
                (
                    slice::frame_tick(&snapshot, *win, view),
                    slice::request(&snapshot, *win, view),
                    pager::resolve_view(&snapshot, *win, view),
                )
            };
            if let Some(tick) = held {
                set_page_view(nvim, *win, tick, view).await?;
            }
            if let Some(paged) = paged {
                set_pager_view(nvim, *win, &paged).await?;
            }
            match request {
                Some(request) => show_slice(nvim, &request).await,
                None => Ok(()),
            }
        }
        InputEvent::PageMouse { .. } => apply_page_mouse(nvim, snapshot, gesture, event).await,
        // The input pump hands it to the preview renderer and never into a batch.
        InputEvent::RawText { .. } => Ok(()),
    }
}

/// The gesture of the pointer over a page that edits in place, from a press of the left button
/// to its release, which the input pump holds across batches. There is one pointer, so one
/// gesture for every window.
#[derive(Debug, Default)]
pub(crate) struct PageGesture(Option<Pressed>);

/// What a [`PageGesture`]'s press landed on, which decides what its drags and release do.
#[derive(Debug)]
enum Pressed {
    /// A cell of the window's grid: the drags and release go to Neovim at the last cell sent.
    Cell {
        /// The window pressed in.
        win: i64,
        /// Its grid.
        grid: u64,
        /// The grid row last sent.
        row: u32,
        /// The grid column last sent.
        col: u32,
    },
    /// Rendered text: a release with no drag since clicks there.
    Text {
        /// The window pressed in.
        win: i64,
        /// Where the press mapped to.
        click: hit::Click,
        /// Whether a drag followed the press.
        dragged: bool,
    },
}

/// Neovim's modifier for a press counted `clicks` times, its multi-click count `2` to `4` for a
/// count above `1`, ahead of [`mouse_modifier`]'s letters.
fn press_modifier(clicks: u32, ctrl: bool, shift: bool, alt: bool) -> String {
    let count = match clicks {
        0 | 1 => String::new(),
        n => n.min(4).to_string(),
    };
    count + &mouse_modifier(ctrl, shift, alt)
}

/// Applies an [`InputEvent::PageMouse`] as specs/edit-in-place.md#clicks says: any button but
/// the left does nothing, and the press decides what `gesture`'s drags and release do.
async fn apply_page_mouse(
    nvim: &mut impl Rpc,
    snapshot: &SharedSnapshot,
    gesture: &mut PageGesture,
    event: &InputEvent,
) -> Result<(), Box<CallError>> {
    let InputEvent::PageMouse {
        win,
        hit,
        button,
        action,
        clicks,
        ctrl,
        shift,
        alt,
    } = event
    else {
        return Ok(());
    };
    if *button != MouseButton::Left {
        return Ok(());
    }
    let target = hit::resolve(&snapshot.read(), *win, hit);
    match action {
        MouseAction::Press => {
            gesture.0 = match target {
                Some(Target::Cell { grid, row, col }) => {
                    let modifier = press_modifier(*clicks, *ctrl, *shift, *alt);
                    nvim_input_mouse(nvim, "left", "press", &modifier, grid, row, col).await?;
                    Some(Pressed::Cell {
                        win: *win,
                        grid,
                        row,
                        col,
                    })
                }
                Some(Target::Text { click, link }) if !link || *alt => Some(Pressed::Text {
                    win: *win,
                    click,
                    dragged: false,
                }),
                _ => None,
            };
            Ok(())
        }
        MouseAction::Drag => match &mut gesture.0 {
            Some(Pressed::Cell {
                win: pressed,
                grid,
                row,
                col,
            }) if *pressed == *win => match target {
                Some(Target::Cell {
                    grid: on,
                    row: r,
                    col: c,
                }) if on == *grid => {
                    (*row, *col) = (r, c);
                    nvim_input_mouse(nvim, "left", "drag", "", on, r, c).await
                }
                _ => Ok(()),
            },
            Some(Pressed::Text { dragged, .. }) => {
                *dragged = true;
                Ok(())
            }
            _ => Ok(()),
        },
        MouseAction::Release => match gesture.0.take() {
            Some(Pressed::Cell {
                win: pressed,
                grid,
                row,
                col,
            }) if pressed == *win => {
                let (row, col) = match target {
                    Some(Target::Cell { grid: on, row, col }) if on == grid => (row, col),
                    _ => (row, col),
                };
                nvim_input_mouse(nvim, "left", "release", "", grid, row, col).await
            }
            Some(Pressed::Text {
                win: pressed,
                click,
                dragged: false,
            }) if pressed == *win => page_click(nvim, pressed, &click).await,
            _ => Ok(()),
        },
    }
}

/// Moves window `win`'s cursor to where `click` landed on its page's rendered text, through the
/// init.lua `wolf_page_click` helper.
async fn page_click(
    nvim: &mut impl Rpc,
    win: i64,
    click: &hit::Click,
) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::PageClick.call()),
            Value::Array(vec![
                Value::from(win),
                Value::from(click.tick),
                Value::from(click.unit_first),
                Value::from(click.line),
                Value::from(click.col),
                Value::from(click.top),
            ]),
        ],
    )
    .await
}

/// Echoes `message` as an `ErrorMsg` into the message history, which shows as a toast: the call
/// `init.lua`'s `echo_error` makes.
async fn echo_error(nvim: &mut impl Rpc, message: &str) -> Result<(), Box<CallError>> {
    echo(nvim, vec![Value::from(message), Value::from("ErrorMsg")]).await
}

/// Echoes the one `chunk`, its text and then any highlight group, into the message history,
/// which shows as a toast.
///
/// It is not sent through [`send`], so a failed echo reports nothing: reporting it would echo
/// again.
async fn echo(nvim: &mut impl Rpc, chunk: Vec<Value>) -> Result<(), Box<CallError>> {
    let _ = nvim
        .request(
            "nvim_echo",
            vec![
                Value::Array(vec![Value::Array(chunk)]),
                Value::from(true),
                Value::Map(vec![]),
            ],
        )
        .await?;
    Ok(())
}

/// Sends `method` with `args` through [`Rpc::request`], and [`report`]s an error answer.
///
/// Neovim shows no error that an RPC request raised, so without this an `nvim_command` whose
/// `write` fails, or a helper that raises, does nothing visible. An error answer still counts
/// as answered: only a transport failure is an `Err`.
async fn send(nvim: &mut impl Rpc, method: &str, args: Vec<Value>) -> Result<(), Box<CallError>> {
    if let Err(err) = nvim.request(method, args).await? {
        report(nvim, method, &err).await?;
    }
    Ok(())
}

/// Logs Neovim's error answer `err` to `method` at `warn`, and echoes the Ex error in it.
///
/// Only an `E<digits>:` Ex error is echoed, from there to the end of its line, as `init.lua`'s
/// `echo_error` takes it. An answer without one is an API validation error, which benign races
/// raise, such as a resize or a focus of a window that just closed, so a toast for it would be
/// noise.
async fn report(nvim: &mut impl Rpc, method: &str, err: &Value) -> Result<(), Box<CallError>> {
    let text = error_text(err);
    tracing::warn!("{method} failed: {text}");
    match ex_error(&text) {
        Some(ex) => echo_error(nvim, ex).await,
        None => Ok(()),
    }
}

/// The message of Neovim's `[type, message]` error answer: its first string element, else the
/// value's own string, else its `Display`.
fn error_text(err: &Value) -> String {
    if let Some(text) = err
        .as_array()
        .and_then(|items| items.iter().find_map(Value::as_str))
    {
        return text.to_owned();
    }
    err.as_str().map_or_else(|| err.to_string(), str::to_owned)
}

/// The Ex error in `text`: from the first `E` that ASCII digits and a `:` follow, to the end of
/// that line. `None` when `text` holds none.
fn ex_error(text: &str) -> Option<&str> {
    text.match_indices('E').find_map(|(start, _)| {
        let rest = &text.as_bytes()[start + 1..];
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        (digits > 0 && rest.get(digits) == Some(&b':'))
            .then(|| text[start..].lines().next().unwrap_or_default())
    })
}

/// Registers wait `id` on `path`'s buffer through the init.lua `wolf_wait_register` helper,
/// which answers `1` for the wait itself when no buffer shows `path`. The path goes as an
/// argument, never into the Lua source.
async fn register_wait(nvim: &mut impl Rpc, path: &Path, id: u64) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::WaitRegister.call()),
            Value::Array(vec![
                Value::from(path.to_string_lossy().as_ref()),
                Value::from(id),
            ]),
        ],
    )
    .await
}

/// Gives Neovim the windows of the panes that edit in place through the init.lua
/// `wolf_set_in_place` helper.
async fn set_in_place(nvim: &mut impl Rpc, wins: &[i64]) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::SetInPlace.call()),
            Value::Array(vec![Value::Array(
                wins.iter().map(|&w| Value::from(w)).collect(),
            )]),
        ],
    )
    .await
}

/// Gives Neovim `view`, the page's view of window `win`, which names the window's frame at
/// `tick`, through the init.lua `wolf_set_page_view` helper.
async fn set_page_view(
    nvim: &mut impl Rpc,
    win: i64,
    tick: u64,
    view: &str,
) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::SetPageView.call()),
            Value::Array(vec![Value::from(win), Value::from(tick), Value::from(view)]),
        ],
    )
    .await
}

/// Gives Neovim `view`, the view of preview window `win`'s page as positions of its scratch,
/// through the init.lua `wolf_set_pager_view` helper.
async fn set_pager_view(
    nvim: &mut impl Rpc,
    win: i64,
    view: &PagerView,
) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::SetPagerView.call()),
            Value::Array(vec![
                Value::from(win),
                Value::from(view.first_line),
                Value::from(view.first_col),
                Value::from(view.last_line),
                Value::from(view.last_col),
            ]),
        ],
    )
    .await
}

/// Asks Neovim for the slice `request` names through the init.lua `wolf_show_slice` helper.
async fn show_slice(nvim: &mut impl Rpc, request: &SliceRequest) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::ShowSlice.call()),
            Value::Array(vec![
                Value::from(request.win),
                Value::from(request.tick),
                Value::from(request.table_first),
                Value::from(request.table_last),
                Value::from(request.anchor),
                Value::from(request.low),
                Value::from(request.high),
            ]),
        ],
    )
    .await
}

/// Splits the current window via the init.lua `wolf_split_pane` helper, invoked over
/// `nvim_exec_lua` with `"h"` for [`SplitOrientation::Horizontal`] and `"v"` for
/// [`SplitOrientation::Vertical`], the letters `wolf_do_split` takes.
async fn split_pane(
    nvim: &mut impl Rpc,
    orientation: SplitOrientation,
) -> Result<(), Box<CallError>> {
    let orient = match orientation {
        SplitOrientation::Horizontal => "h",
        SplitOrientation::Vertical => "v",
    };
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::SplitPane.call()),
            Value::Array(vec![Value::from(orient)]),
        ],
    )
    .await
}

/// Sends already-translated key notation to Neovim via `nvim_input`.
///
/// This is the single key-delivery point shared by both the per-event
/// [`apply`] path and the batched [`apply_batch`] live-input pump, so key
/// translation is never duplicated.
async fn nvim_input(nvim: &mut impl Rpc, notation: String) -> Result<(), Box<CallError>> {
    send(nvim, "nvim_input", vec![Value::from(notation)]).await
}

/// Pastes text into the active document via `nvim_paste`.
///
/// `nvim_paste(data, crlf, phase)` with `crlf = true` (translate CRLF) and
/// `phase = -1` (a single, non-streamed paste) inserts correctly in normal,
/// insert, visual, and cmdline modes — no mode branching needed.
async fn nvim_paste(nvim: &mut impl Rpc, text: &str) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_paste",
        vec![Value::from(text), Value::from(true), Value::from(-1i64)],
    )
    .await
}

async fn command(nvim: &mut impl Rpc, cmd: &str) -> Result<(), Box<CallError>> {
    send(nvim, "nvim_command", vec![Value::from(cmd)]).await
}

/// Runs Ex command `cmd` on `path`, with `!` when `bang`, through the init.lua `wolf_path_cmd`
/// helper. The path travels as an argument, never in command text, so no file name is parsed as
/// Ex; the helper echoes a failure, which shows as a message toast.
async fn path_command(
    nvim: &mut impl Rpc,
    cmd: &str,
    path: &Path,
    bang: bool,
) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::PathCmd.call()),
            Value::Array(vec![
                Value::from(cmd),
                Value::from(path.to_string_lossy().as_ref()),
                Value::from(bang),
            ]),
        ],
    )
    .await
}

/// Runs Ex command `cmd` on `path` with buffer `buf` current, as [`path_command`] does, through
/// the init.lua `wolf_buf_path_cmd` helper, which leaves the current window and buffer as they
/// were. An invalid `buf` echoes E86, which shows as a message toast.
async fn buf_path_command(
    nvim: &mut impl Rpc,
    buf: i64,
    cmd: &str,
    path: &Path,
    bang: bool,
) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::BufPathCmd.call()),
            Value::Array(vec![
                Value::from(buf),
                Value::from(cmd),
                Value::from(path.to_string_lossy().as_ref()),
                Value::from(bang),
            ]),
        ],
    )
    .await
}

/// Opens `path` with `:edit` through [`path_command`] and then jumps the
/// cursor to `line`/`col` via `nvim_win_set_cursor(0, [line, col])`.
///
/// `line` is 1-based (matching both ripgrep's `line_number` and
/// `nvim_win_set_cursor`'s row convention); `col` is a 0-based byte offset
/// (matching ripgrep's submatch start and `nvim_win_set_cursor`'s column
/// convention). Neovim clamps an out-of-range line/column to the buffer, so a
/// stale match never errors. The two calls happen back-to-back in one
/// input-pump step so the edit and the cursor placement are ordered.
async fn open_at(
    nvim: &mut impl Rpc,
    path: &Path,
    line: u64,
    col: u64,
) -> Result<(), Box<CallError>> {
    path_command(nvim, "edit", path, false).await?;
    send(
        nvim,
        "nvim_win_set_cursor",
        vec![
            Value::from(0),
            Value::Array(vec![Value::from(line), Value::from(col)]),
        ],
    )
    .await
}

/// Switches window `win` to buffer `bufnr` via the init.lua `wolf_switch_buffer`
/// helper (a window-scoped `nvim_win_set_buf` plus per-pane view restoration),
/// invoked over `nvim_exec_lua` so the set-buffer and the view restore happen
/// atomically in one Lua call.
async fn switch_buffer(nvim: &mut impl Rpc, win: i64, bufnr: i64) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::SwitchBuffer.call()),
            Value::Array(vec![Value::from(win), Value::from(bufnr)]),
        ],
    )
    .await
}

/// Binds history entry `target` into window `win`, and answers whether it landed: whether the
/// helper answered a buffer number above `0`.
///
/// An [`Edit`](NavTarget::Edit) goes through `wolf_history_open`, a
/// [`Preview`](NavTarget::Preview) through `wolf_preview_file` and an
/// [`Untitled`](NavTarget::Untitled) through `wolf_history_set_buf`, each window-scoped, with
/// `win` and the path or buffer number as varargs. An error answer is logged and answers `false`.
///
/// A move that lands is followed by [`sync_windows`], so its emit is folded before the pump takes
/// the next move: the helpers' own emit is scheduled, and a next move that stepped first would
/// fold it as a genuine navigation.
pub(crate) async fn history_move(
    nvim: &mut impl Rpc,
    win: i64,
    target: &NavTarget,
) -> Result<bool, Box<CallError>> {
    let (helper, arg) = match target {
        NavTarget::Edit { path } => (
            LuaHelper::HistoryOpen,
            Value::from(path.to_string_lossy().as_ref()),
        ),
        NavTarget::Preview { source } => (
            LuaHelper::PreviewFile,
            Value::from(source.to_string_lossy().as_ref()),
        ),
        NavTarget::Untitled { bufnr } => (LuaHelper::HistorySetBuf, Value::from(*bufnr)),
    };
    let args = vec![
        Value::from(helper.call_returning()),
        Value::Array(vec![Value::from(win), arg]),
    ];
    let landed = match nvim.request("nvim_exec_lua", args).await? {
        Ok(bufnr) => bufnr.as_i64().is_some_and(|bufnr| bufnr > 0),
        Err(err) => {
            tracing::warn!("history move for win {win} failed: {}", error_text(&err));
            false
        }
    };
    if landed {
        sync_windows(nvim).await?;
    }
    Ok(landed)
}

/// Re-emits `wolf_windows` synchronously through `wolf_sync_windows`, which returns only once
/// core has folded the emit (its `wolf_barrier` request).
async fn sync_windows(nvim: &mut impl Rpc) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::SyncWindows.call_without_args()),
            Value::Array(vec![]),
        ],
    )
    .await
}

/// Applies `view` to window `win` via the init.lua `wolf_set_window_cursor` helper, invoked
/// over `nvim_exec_lua`, which runs it inside `nvim_win_call(win, …)` so it never touches the
/// current window.
async fn set_window_cursor(
    nvim: &mut impl Rpc,
    win: i64,
    view: crate::WindowCursor,
) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::SetWindowCursor.call()),
            Value::Array(vec![
                Value::from(win),
                Value::from(view.cursor.line),
                Value::from(view.cursor.col),
                Value::from(view.top_line),
            ]),
        ],
    )
    .await
}

/// Resizes window grid `grid` via `nvim_ui_try_resize_grid`, then has the init.lua
/// `wolf_recount_scroll_rows` helper count its window's rows again, invoked over
/// `nvim_exec_lua`: a grid resize changes the window's text width and height but fires no
/// `WinScrolled` or `WinResized`, so nothing in Neovim would count them.
async fn resize_grid(
    nvim: &mut impl Rpc,
    grid: u64,
    cols: u16,
    rows: u16,
) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_ui_try_resize_grid",
        vec![Value::from(grid), Value::from(cols), Value::from(rows)],
    )
    .await?;
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::RecountScrollRows.call_without_args()),
            Value::Array(vec![]),
        ],
    )
    .await
}

/// Scrolls window `win` to screen row `row` via the init.lua `wolf_scroll_to_row` helper,
/// invoked over `nvim_exec_lua`, which runs it inside `nvim_win_call(win, …)` so it never
/// touches the current window. Neovim reads an integer as an `i64`, so a row past `i64::MAX`
/// goes as `i64::MAX`, which the helper clamps to the window's last screen.
async fn scroll_to_row(nvim: &mut impl Rpc, win: i64, row: u64) -> Result<(), Box<CallError>> {
    let row = i64::try_from(row).unwrap_or(i64::MAX);
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::ScrollToRow.call()),
            Value::Array(vec![Value::from(win), Value::from(row)]),
        ],
    )
    .await
}

/// Toggles the terminal drawer on terminal `id` via the init.lua `wolf_toggle_terminal`
/// helper, invoked over `nvim_exec_lua`. The helper shows the terminal's placeholder in a
/// bottom split of the current tabpage; when that split already shows it, the helper makes it
/// current if another window is, and closes it if it is current. The placeholder is
/// `bufhidden=hide`, so the terminal outlives the window.
async fn toggle_terminal(nvim: &mut impl Rpc, id: TerminalId) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::ToggleTerminal.call()),
            Value::Array(vec![Value::from(id.0)]),
        ],
    )
    .await
}

/// Shows session `id` in `target` via the init.lua `wolf_terminal_bind` helper, invoked over
/// `nvim_exec_lua`, as [`crate::WolfCore::bind_terminal`] does but in input order.
async fn bind_terminal(
    nvim: &mut impl Rpc,
    id: TerminalId,
    target: TerminalTarget,
) -> Result<(), Box<CallError>> {
    let (win, split) = target.bind_args();
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::TerminalBind.call()),
            Value::Array(vec![
                Value::from(id.0),
                Value::from(win),
                Value::from(split),
            ]),
        ],
    )
    .await
}

/// Opens a new terminal in the current window via the init.lua `wolf_open_terminal` helper,
/// invoked over `nvim_exec_lua`: the path a typed `:terminal` takes.
async fn new_terminal(nvim: &mut impl Rpc) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::OpenTerminal.call_without_args()),
            Value::Array(vec![]),
        ],
    )
    .await
}

/// Opens a new empty buffer and names it the next free `Untitled N.md` via the
/// init.lua `wolf_new_untitled` helper, invoked over `nvim_exec_lua`. The helper
/// runs `:enew`, then names + markdown-types the buffer (choosing the first name
/// colliding with neither an existing buffer nor a file on disk in cwd) without
/// writing it to disk.
async fn new_untitled(nvim: &mut impl Rpc) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::NewUntitled.call_without_args()),
            Value::Array(vec![]),
        ],
    )
    .await
}

/// Closes the current window via the init.lua `wolf_close_pane` helper, invoked over
/// `nvim_exec_lua`. A pane that is not the tab's last, or the drawer, closes; the tab's last
/// pane takes `:q`'s path, which refuses unsaved changes or notifies `close_tab`.
async fn close_pane(nvim: &mut impl Rpc) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::ClosePane.call_without_args()),
            Value::Array(vec![]),
        ],
    )
    .await
}

/// Re-homes the current anonymous buffer into cwd as an `Untitled N.md` name via
/// the init.lua `wolf_name_untitled_current` helper, invoked over
/// `nvim_exec_lua`. The helper is GUARDED: it is a no-op unless the current
/// buffer is a normal, unmodified, non-preview buffer whose name is empty or an
/// existing (not-yet-saved) Untitled name — so a real, saved file is never
/// renamed by a `chdir`.
async fn name_untitled_current(nvim: &mut impl Rpc) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::NameUntitledCurrent.call_without_args()),
            Value::Array(vec![]),
        ],
    )
    .await
}

/// Toggles the active buffer's content width via the init.lua
/// `wolf_toggle_full_width` helper, invoked over `nvim_exec_lua`. The helper flips
/// `b:wolf_full_width` on the effective buffer (the SOURCE buffer when the active
/// pane is a preview scratch) and re-emits the current-file / per-window
/// full-width / previews notifications so the front-end resizes the content.
async fn toggle_full_width(nvim: &mut impl Rpc) -> Result<(), Box<CallError>> {
    send(
        nvim,
        "nvim_exec_lua",
        vec![
            Value::from(LuaHelper::ToggleFullWidth.call_without_args()),
            Value::Array(vec![]),
        ],
    )
    .await
}

/// Forwards the OS focus state to the captive Neovim UI via `nvim_ui_set_focus`
/// (arity 1, a single bool). `gained = true` makes nvim fire `FocusGained`,
/// `false` makes it fire `FocusLost`. Inlined like the `Resize` arm — there is no
/// `NvimProcess::set_focus` wrapper.
async fn set_ui_focus(nvim: &mut impl Rpc, gained: bool) -> Result<(), Box<CallError>> {
    send(nvim, "nvim_ui_set_focus", vec![Value::from(gained)]).await
}

async fn apply_mouse(nvim: &mut impl Rpc, ev: &MouseEvent) -> Result<(), Box<CallError>> {
    let button = match ev.button {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
        MouseButton::Middle => "middle",
    };
    let action = match ev.action {
        MouseAction::Press => "press",
        MouseAction::Release => "release",
        MouseAction::Drag => "drag",
    };
    let modifier = mouse_modifier(ev.ctrl, ev.shift, ev.alt);
    nvim_input_mouse(nvim, button, action, &modifier, ev.grid, ev.row, ev.col).await
}

async fn apply_scroll(nvim: &mut impl Rpc, ev: &ScrollEvent) -> Result<(), Box<CallError>> {
    let action = match ev.direction {
        ScrollDirection::Up => "up",
        ScrollDirection::Down => "down",
        ScrollDirection::Left => "left",
        ScrollDirection::Right => "right",
    };
    nvim_input_mouse(nvim, "wheel", action, "", ev.grid, ev.row, ev.col).await
}

async fn nvim_input_mouse(
    nvim: &mut impl Rpc,
    button: &str,
    action: &str,
    modifier: &str,
    grid: u64,
    row: u32,
    col: u32,
) -> Result<(), Box<CallError>> {
    // `grid` 0 is the default grid; under `ext_multigrid` a window grid (`>= 2`) targets
    // that pane, and row/col are then grid-local.
    send(
        nvim,
        "nvim_input_mouse",
        vec![
            Value::from(button),
            Value::from(action),
            Value::from(modifier),
            Value::from(grid),
            Value::from(u64::from(row)),
            Value::from(u64::from(col)),
        ],
    )
    .await
}

fn mouse_modifier(ctrl: bool, shift: bool, alt: bool) -> String {
    let mut m = String::new();
    if ctrl {
        m.push_str("C-");
    }
    if shift {
        m.push_str("S-");
    }
    if alt {
        m.push_str("A-");
    }
    m
}

fn key_base(key: Key) -> String {
    match key {
        Key::Char(c) => {
            if c == '<' {
                "lt".to_string()
            } else {
                c.to_string()
            }
        }
        Key::Enter => "CR".to_string(),
        Key::Esc => "Esc".to_string(),
        Key::Tab => "Tab".to_string(),
        Key::Backspace => "BS".to_string(),
        Key::Delete => "Del".to_string(),
        Key::Left => "Left".to_string(),
        Key::Right => "Right".to_string(),
        Key::Up => "Up".to_string(),
        Key::Down => "Down".to_string(),
        Key::Home => "Home".to_string(),
        Key::End => "End".to_string(),
        Key::PageUp => "PageUp".to_string(),
        Key::PageDown => "PageDown".to_string(),
        Key::F(n) => format!("F{n}"),
        Key::Insert => "Insert".to_string(),
    }
}

#[cfg(test)]
mod tests {
    //! Pins [`InputEvent::is_typing`], which decides what a restart drops as typing, and
    //! [`InputEvent::is_fast_input`], which decides what the pump may send past a waiting
    //! call. The end-to-end drop is covered by `tests/nvim_restart.rs`, and the release by
    //! `tests/prompt_input.rs`. Also pins [`report`]'s rule for which error answers it echoes;
    //! the toast they reach is covered by `tests/save_open.rs`.

    use std::path::PathBuf;

    use super::*;

    /// One value of each typing variant.
    fn typing_events() -> Vec<InputEvent> {
        vec![
            InputEvent::Key(KeyEvent {
                key: Key::Char('i'),
                ctrl: false,
                shift: false,
                alt: false,
                meta: false,
            }),
            InputEvent::Paste {
                text: "pasted".to_string(),
            },
            InputEvent::Mouse(MouseEvent {
                button: MouseButton::Left,
                action: MouseAction::Press,
                grid: 1,
                row: 0,
                col: 0,
                ctrl: false,
                shift: false,
                alt: false,
            }),
            InputEvent::Scroll(ScrollEvent {
                direction: ScrollDirection::Down,
                grid: 1,
                row: 0,
                col: 0,
            }),
            InputEvent::ScrollToRow { win: 1000, row: 7 },
            InputEvent::PageMouse {
                win: 1000,
                hit: "null".to_string(),
                button: MouseButton::Left,
                action: MouseAction::Press,
                clicks: 1,
                ctrl: false,
                shift: false,
                alt: false,
            },
        ]
    }

    /// A spread of state variants, which must still apply across a restart.
    fn state_events() -> Vec<InputEvent> {
        vec![
            InputEvent::Resize { cols: 80, rows: 24 },
            InputEvent::ResizeGrid {
                grid: 2,
                cols: 40,
                rows: 12,
            },
            InputEvent::FocusWin { win: 1000 },
            InputEvent::SetBackground { dark: true },
            InputEvent::SetUiFocus { gained: true },
            InputEvent::ToggleTerminal { id: TerminalId(1) },
            InputEvent::BindTerminal {
                id: TerminalId(1),
                target: TerminalTarget::Split {
                    win: 0,
                    orientation: SplitOrientation::Vertical,
                },
            },
            InputEvent::Open {
                path: PathBuf::from("a.txt"),
            },
            InputEvent::Save,
        ]
    }

    #[test]
    fn keys_paste_mouse_and_scroll_are_typing() {
        for ev in typing_events() {
            assert!(ev.is_typing(), "{ev:?} must be typing");
        }
    }

    #[test]
    fn resize_focus_background_open_and_save_are_state() {
        for ev in state_events() {
            assert!(!ev.is_typing(), "{ev:?} must be state, not typing");
        }
    }

    /// An [`Rpc`] that records each request and answers it `nil`.
    #[derive(Default)]
    struct Recorder {
        requests: Vec<(String, Vec<Value>)>,
    }

    impl Rpc for Recorder {
        fn request(
            &mut self,
            method: &str,
            args: Vec<Value>,
        ) -> impl Future<Output = CallResult> + Send {
            self.requests.push((method.to_owned(), args));
            std::future::ready(Ok(Ok(Value::Nil)))
        }
    }

    /// A `tracing` writer into a shared buffer.
    #[derive(Clone, Default)]
    struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for LogBuffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Runs [`report`] on `err` against a [`Recorder`], under a subscriber local to this
    /// thread, and returns what it logged and the requests it made.
    fn run_report(err: &Value) -> (String, Vec<(String, Vec<Value>)>) {
        let log = LogBuffer::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        let mut recorder = Recorder::default();
        tracing::subscriber::with_default(subscriber, || {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("failed to build the runtime")
                .block_on(report(&mut recorder, "nvim_command", err))
                .expect("report against the recorder must not fail");
        });
        let text = String::from_utf8(log.0.lock().unwrap().clone()).expect("log is UTF-8");
        (text, recorder.requests)
    }

    #[test]
    fn report_logs_an_error_answer_and_echoes_its_ex_error() {
        let err = Value::Array(vec![
            Value::from(0),
            Value::from("Vim(write):E505: \"x\" is read-only (add ! to override)"),
        ]);
        let (log, requests) = run_report(&err);
        assert!(
            log.contains("nvim_command failed:") && log.contains("E505"),
            "the error answer must be logged at warn, naming the method; the log reads {log:?}"
        );
        let [(method, args)] = requests.as_slice() else {
            panic!("report must make exactly one request, the echo; it made {requests:?}");
        };
        assert_eq!(method, "nvim_echo", "the one request must be the echo");
        let chunk_text = args
            .first()
            .and_then(Value::as_array)
            .and_then(|chunks| chunks.first())
            .and_then(Value::as_array)
            .and_then(|chunk| chunk.first())
            .and_then(Value::as_str);
        assert_eq!(
            chunk_text,
            Some("E505: \"x\" is read-only (add ! to override)"),
            "the echo must carry the Ex error alone, from its E number to the end of its line; \
             it carried {args:?}"
        );
    }

    #[test]
    fn report_only_logs_an_error_answer_without_an_ex_error() {
        let err = Value::Array(vec![Value::from(1), Value::from("Invalid window id: 1004")]);
        let (log, requests) = run_report(&err);
        assert!(
            log.contains("Invalid window id: 1004"),
            "an error answer without an Ex error must still be logged; the log reads {log:?}"
        );
        assert!(
            requests.is_empty(),
            "an error answer without an Ex error must echo nothing; report made {requests:?}"
        );
    }

    #[test]
    fn keys_mouse_and_scroll_are_fast_input_and_paste_and_page_mouse_are_not() {
        for ev in typing_events() {
            let fast = !matches!(
                ev,
                InputEvent::Paste { .. }
                    | InputEvent::ScrollToRow { .. }
                    | InputEvent::PageMouse { .. }
            );
            assert_eq!(
                ev.is_fast_input(),
                fast,
                "{ev:?}: is_fast_input must be {fast}"
            );
        }
        for ev in state_events() {
            assert!(!ev.is_fast_input(), "{ev:?} must not be fast input");
        }
    }

    /// A page's mouse event dismisses the toast, as a grid's does.
    #[test]
    fn a_page_mouse_event_dismisses_the_toast() {
        let ev = InputEvent::PageMouse {
            win: 1000,
            hit: "null".to_string(),
            button: MouseButton::Left,
            action: MouseAction::Press,
            clicks: 1,
            ctrl: false,
            shift: false,
            alt: false,
        };
        assert!(ev.is_toast_dismissing(), "{ev:?} must dismiss the toast");
    }
}

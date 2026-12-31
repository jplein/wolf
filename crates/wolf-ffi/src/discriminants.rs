//! The discriminant modules, whose constants are the integers an enum variant or a flag bit
//! crosses the bridge as. Swift decodes and mirrors them by value, so a value is appended, never
//! renumbered or reused. [`DISCRIMINANT_TABLES`] names every module, so that
//! `BridgeDiscriminantTests` can check each Swift mirror against its module over the bridge.

/// Declares a discriminant module's constants, each with its doc, and its `ALL`, which lists every
/// constant with its value for [`wolf_ffi_discriminant`](crate::wolf_ffi_discriminant). So no
/// constant can be added without joining `ALL`, and a module missing from [`DISCRIMINANT_TABLES`]
/// leaves its `ALL` unused, which clippy's `-D warnings` fails as dead code.
macro_rules! discriminants {
    ($ty:ty; $($(#[$doc:meta])* $name:ident = $value:expr,)*) => {
        $($(#[$doc])* pub const $name: $ty = $value;)*
        /// Every constant of this module, by name and value, in declaration order.
        pub(crate) const ALL: &[(&str, u32)] = &[$((stringify!($name), $name as u32),)*];
    };
}

/// `FfiKeyEvent.kind` discriminants. These mirror the variant order of
/// [`wolf_core::Key`] and MUST match the Swift `KeyKind` enum in `WolfKeyMap`. They are the
/// single source of truth consumed by
/// [`key_event_from_ffi`](crate::core_handle::key_event_from_ffi).
pub(crate) mod kind {
    discriminants! {
        u8;
        /// A printable character (the glyph rides in `FfiKeyEvent::ch`).
        CHAR = 0,
        /// The Enter / Return key.
        ENTER = 1,
        /// The Escape key.
        ESC = 2,
        /// The Tab key.
        TAB = 3,
        /// The Backspace key.
        BACKSPACE = 4,
        /// The forward-delete key.
        DELETE = 5,
        /// The Left arrow.
        LEFT = 6,
        /// The Right arrow.
        RIGHT = 7,
        /// The Up arrow.
        UP = 8,
        /// The Down arrow.
        DOWN = 9,
        /// The Home key.
        HOME = 10,
        /// The End key.
        END = 11,
        /// The Page Up key.
        PAGE_UP = 12,
        /// The Page Down key.
        PAGE_DOWN = 13,
        /// A function key (number in `FfiKeyEvent::fnum`).
        FUNCTION = 14,
        /// The Insert key.
        INSERT = 15,
    }
}

/// Cell style flag bits packed into [`FfiCell::flags`](crate::FfiCell::flags) and
/// [`FfiGridRow::flags`](crate::FfiGridRow::flags).
pub(crate) mod flag {
    discriminants! {
        u8;
        /// Bold text.
        BOLD = 1 << 0,
        /// Italic text.
        ITALIC = 1 << 1,
        /// Underlined text.
        UNDERLINE = 1 << 2,
        /// Curly underline.
        UNDERCURL = 1 << 3,
        /// Strikethrough text.
        STRIKETHROUGH = 1 << 4,
    }
}

/// The is-set bit of a colour in an [`FfiGridRow`](crate::FfiGridRow) array, above its packed
/// `0x00RRGGBB`.
pub(crate) mod packed_color {
    discriminants! {
        u32;
        /// Set on a colour that is set; an unset colour is `0`.
        SET = 1 << 24,
    }
}

/// The cursor-shape discriminants packed into [`FfiFrame`](crate::FfiFrame)'s `cursor_shape`,
/// mirroring [`wolf_core::CursorShape`].
pub(crate) mod cursor_shape {
    discriminants! {
        u8;
        /// A full-cell block cursor.
        BLOCK = 0,
        /// A horizontal bar cursor.
        HORIZONTAL = 1,
        /// A vertical bar cursor.
        VERTICAL = 2,
    }
}

/// The appearance-mode discriminants packed into [`FfiConfig`](crate::FfiConfig)'s `appearance`,
/// mirroring [`wolf_core::Appearance`].
///
/// The single source of truth shared with the Swift `AppearanceMode` port (a
/// `UInt8` raw-value enum in `WolfKeyMap`).
pub(crate) mod appearance {
    discriminants! {
        u8;
        /// Follow the macOS system appearance (`auto`).
        AUTO = 0,
        /// Force dark mode (`dark`).
        DARK = 1,
        /// Force light mode (`light`).
        LIGHT = 2,
    }
}

/// The layout-intent kind discriminants packed into
/// [`FfiLayoutIntent::kind`](crate::FfiLayoutIntent::kind).
///
/// The single source of truth shared with the Swift `IntentKind` and the
/// `WolfKeyMapTests` / `tests/panes.rs` discriminant contract.
pub(crate) mod intent_kind {
    discriminants! {
        u8;
        /// A window SPLIT was performed by nvim (carries orientation + from + win).
        SPLIT = 0,
        /// A PURE focus-direction move request (carries dir + from).
        FOCUS_DIR = 1,
        /// The terminal DRAWER was opened by nvim (carries just win — the new drawer
        /// window). Append-only/last: never reorder (contract with the Swift port).
        DRAWER_OPEN = 2,
    }
}

/// The command-kind discriminants packed into [`FfiCommand::kind`](crate::FfiCommand::kind).
///
/// The Rust side's record of each [`wolf_core::Command`] discriminant, append-only: a
/// value never moves once shipped, and a removed command's value joins [`command_kind::RETIRED`],
/// never reused. The values run from `0` with no gap but the retired ones. `tests/commands.rs`
/// requires the [`wolf_core::COMMAND_SPECS`] rows to drain as these values in order, and the
/// Swift `CommandKind` port is checked against them over the bridge.
pub(crate) mod command_kind {
    discriminants! {
        u8;
        /// Open a new editor window.
        NEW_WINDOW = 0,
        /// Close the focused window.
        CLOSE_WINDOW = 1,
        /// Quit the whole application.
        QUIT_APPLICATION = 2,
        /// Hide the application.
        HIDE_APPLICATION = 3,
        /// Minimize the focused window.
        MINIMIZE_WINDOW = 4,
        /// Open the file-picker overlay to jump to a file.
        GO_TO_FILE = 5,
        /// Open a native dialog to open a file anywhere.
        OPEN_FILE = 6,
        /// Open a native dialog to change the working directory to a folder.
        OPEN_FOLDER = 7,
        /// Close the current split (the pane), not the buffer; on the tab's last pane, close the
        /// tab as `:q` does there.
        CLOSE_PANE = 8,
        /// Open a new empty buffer in the current window.
        NEW_BUFFER = 9,
        /// Reset the font size to the configured default.
        RESET_FONT_SIZE = 10,
        /// Increase the font size by one point.
        INCREASE_FONT_SIZE = 11,
        /// Decrease the font size by one point.
        DECREASE_FONT_SIZE = 12,
        /// Open the command-palette overlay (the palette's own invoking command).
        COMMAND_PALETTE = 13,
        /// Copy the visual-mode selection to the system clipboard.
        COPY = 14,
        /// Paste from the system clipboard into the active document.
        PASTE = 15,
        /// Open the buffer-picker overlay to fuzzy-switch among open buffers.
        BUFFER_PICKER = 16,
        /// Open a new tab in the current window.
        NEW_TAB = 17,
        /// Render the active Markdown buffer as HTML in a preview pane.
        PREVIEW = 18,
        /// Navigate from a preview pane back to its source file (inverse of preview), or make a
        /// pane that edits in place a plain edit pane where it stands; nothing from any other
        /// pane.
        EDIT = 19,
        /// Toggle the terminal drawer (a bottom split on the core's drawer session).
        TERMINAL = 20,
        /// Toggle the active buffer between the default column cap,
        /// `PaneContainerView.maxGridCols`, and full pane width (`b:wolf_full_width`).
        FULL_WIDTH = 22,
        /// Toggle the sidebar (collapse/expand) — a native-only AppKit action.
        TOGGLE_SIDEBAR = 23,
        /// Reveal the sidebar showing the file/project tree — a native-only AppKit
        /// action.
        SIDEBAR_SHOW_PROJECT = 24,
        /// Reveal the sidebar showing the search UI (and focus the search field) — a
        /// native-only AppKit action.
        SEARCH_IN_PROJECT = 25,
        /// Preview the active pane's Markdown file in another pane (reuse or split
        /// right).
        PREVIEW_IN_OTHER_PANE = 26,
        /// Edit the active preview's source, or the buffer of a pane that edits in place, in
        /// another pane (reuse or split, the edit pane lands left).
        EDIT_IN_OTHER_PANE = 27,
        /// Split the active pane into two stacked panes, as Vim's `:split`.
        SPLIT_HORIZONTAL = 28,
        /// Split the active pane into two side-by-side panes, as Vim's `:vsplit`.
        SPLIT_VERTICAL = 29,
        /// Toggle the active pane between zoomed, over the whole pane area, and not.
        ZOOM_PANE = 30,
        /// Close Tab: close the tab, and its window on its last tab, once the tab's Neovim
        /// finds nothing unsaved, or at once when the tab detaches from its session. Also what
        /// the `:q` family sends, and the `:qa` family outside a session server.
        CLOSE_TAB = 31,
        /// Open a new terminal in the active pane, the drawer included, as `:terminal` does.
        NEW_TERMINAL = 32,
        /// Open the terminal picker to show a terminal in the active pane, the drawer included.
        SHOW_TERMINAL = 33,
        /// Open the terminal picker to hang a terminal up.
        KILL_TERMINAL = 34,
        /// Show Open Remote Folder's dialog, for a machine and a path there.
        OPEN_REMOTE_FOLDER = 35,
        /// Open the session picker over the running and saved sessions.
        SESSIONS = 36,
        /// End the tab's session, or close the tab as Close Tab does when its Neovim ends with it.
        END_SESSION = 37,
        /// Rename the focused pane's terminal, or open the terminal picker to rename one.
        RENAME_TERMINAL = 38,
        /// Set the active pane's theme to Traditional, and the default.
        PREVIEW_THEME_TRADITIONAL = 39,
        /// Set the active pane's theme to Modern, and the default.
        PREVIEW_THEME_MODERN = 40,
        /// Set the active pane's theme to Manuscript, and the default.
        PREVIEW_THEME_MANUSCRIPT = 41,
        /// Edit in Place: make the active pane, a plain edit pane on Markdown or a preview pane,
        /// edit in place.
        EDIT_IN_PLACE = 43,
    }

    /// The values no command holds: a removed command's, never reused. Swift decodes each as
    /// it decodes any value no constant holds.
    pub(crate) const RETIRED: &[u8] = &[21, 42];
}

/// The palette-row-kind discriminants packed into
/// [`FfiCommandRow::row_kind`](crate::FfiCommandRow::row_kind).
///
/// The single source of truth shared with the Swift `PaletteSeam.PaletteRowKind`
/// port, mirroring the variant order of [`wolf_core::PaletteRowKind`].
pub(crate) mod palette_row_kind {
    discriminants! {
        u8;
        /// A static registry command row (dispatched via the command channel).
        STATIC_COMMAND = 0,
        /// A "Switch to Window" row (raises the window at `window_index`).
        SWITCH_WINDOW = 1,
        /// An "Open Recent Folder" row: Open Folder on the folder at `path`, or Open Remote
        /// Folder on it when `machine` is not `""`.
        OPEN_RECENT = 2,
    }
}

/// The split-orientation discriminants packed into
/// [`FfiLayoutIntent::orientation`](crate::FfiLayoutIntent::orientation) and
/// [`FfiPaneLayout::node_orientations`](crate::FfiPaneLayout::node_orientations), and taken by
/// [`WolfCoreHandle::pane_split`](crate::WolfCoreHandle::pane_split), mirroring the variant
/// order of [`wolf_core::SplitOrientation`].
pub(crate) mod orientation {
    discriminants! {
        u8;
        /// Panes stacked top/bottom (`:split` / `<C-w>s`).
        HORIZONTAL = 0,
        /// Panes side by side (`:vsplit` / `<C-w>v`).
        VERTICAL = 1,
    }
}

/// The focus-direction discriminants packed into
/// [`FfiLayoutIntent::dir`](crate::FfiLayoutIntent::dir), mirroring the variant order of
/// [`wolf_core::FocusDir`].
pub(crate) mod focus_dir {
    discriminants! {
        u8;
        /// Move focus to the pane on the left.
        LEFT = 0,
        /// Move focus to the pane on the right.
        RIGHT = 1,
        /// Move focus to the pane above.
        UP = 2,
        /// Move focus to the pane below.
        DOWN = 3,
    }
}

/// The mouse-button discriminants packed into
/// [`FfiMouseEvent::button`](crate::FfiMouseEvent::button) and
/// [`FfiPageMouse::button`](crate::FfiPageMouse::button), mirroring the variant order of
/// [`wolf_core::MouseButton`].
///
/// The single source of truth shared with the Swift `MouseButton` and
/// the `tests/mouse_scroll.rs` discriminant contract, consumed by
/// [`mouse_button_from_ffi`](crate::core_handle::mouse_button_from_ffi).
pub(crate) mod mouse_button {
    discriminants! {
        u8;
        /// The left mouse button.
        LEFT = 0,
        /// The right mouse button.
        RIGHT = 1,
        /// The middle mouse button.
        MIDDLE = 2,
        /// No button: motion with nothing held, for [`crate::WolfCoreHandle::terminal_mouse`] only.
        NONE = 3,
    }
}

/// The mouse-action discriminants packed into
/// [`FfiMouseEvent::action`](crate::FfiMouseEvent::action) and
/// [`FfiPageMouse::action`](crate::FfiPageMouse::action), mirroring the variant order of
/// [`wolf_core::MouseAction`].
///
/// The single source of truth shared with the Swift `MouseAction` and
/// `tests/mouse_scroll.rs`, consumed by
/// [`mouse_action_from_ffi`](crate::core_handle::mouse_action_from_ffi).
pub(crate) mod mouse_action {
    discriminants! {
        u8;
        /// Button pressed.
        PRESS = 0,
        /// Button released.
        RELEASE = 1,
        /// Pointer dragged with the button held.
        DRAG = 2,
    }
}

/// The pane-kind discriminants of the application-state builder and readers,
/// mirroring the variant order of [`wolf_core::app_state::Pane`].
pub(crate) mod pane_kind {
    discriminants! {
        u8;
        /// An editor pane.
        EDIT = 0,
        /// A Markdown preview pane.
        PREVIEW = 1,
        /// A terminal pane.
        TERMINAL = 2,
    }
}

/// The pane-reference discriminants of a tab's `focused` and `zoomed`, carried
/// beside an index that only [`pane_ref::PANE`] reads.
pub(crate) mod pane_ref {
    discriminants! {
        u8;
        /// No reference: nothing focused or zoomed to restore.
        NONE = 0,
        /// The pane at the index, in depth-first order.
        PANE = 1,
        /// The terminal drawer.
        DRAWER = 2,
    }
}

/// The sidebar-mode discriminants, mirroring [`wolf_core::app_state::SidebarMode`]
/// after an "unset" of their own.
pub(crate) mod sidebar_mode {
    discriminants! {
        u8;
        /// No mode to restore.
        UNSET = 0,
        /// The file tree.
        TREE = 1,
        /// The content-search panel.
        SEARCH = 2,
    }
}

/// The discriminants of an optional boolean read back across the bridge.
pub(crate) mod tristate {
    discriminants! {
        u8;
        /// Nothing to restore.
        UNSET = 0,
        /// `false`.
        OFF = 1,
        /// `true`.
        ON = 2,
    }
}

/// The scroll-direction discriminants packed into
/// [`FfiScrollEvent::direction`](crate::FfiScrollEvent::direction), mirroring the variant order of
/// [`wolf_core::ScrollDirection`].
///
/// The single source of truth shared with the Swift `ScrollDir` and
/// `tests/mouse_scroll.rs`, consumed by
/// [`scroll_event_from_ffi`](crate::core_handle::scroll_event_from_ffi).
pub(crate) mod scroll_dir {
    discriminants! {
        u8;
        /// Scroll up (decreases the viewport `topline`).
        UP = 0,
        /// Scroll down (increases the viewport `topline`).
        DOWN = 1,
        /// Scroll left.
        LEFT = 2,
        /// Scroll right.
        RIGHT = 3,
    }
}

/// The captive-nvim liveness discriminants returned by
/// [`WolfCoreHandle::liveness`](crate::WolfCoreHandle::liveness), mirroring
/// [`wolf_core::Liveness::to_u8`] (`Alive` / `NotResponding` / `Dead` = `0` / `1` / `2`).
///
/// The single source of truth shared with the Swift `NvimLiveness` and
/// `NvimStatusOverlayView` (which drives the "crashed" / "not responding" overlay
/// off this value). A shut-down core reads as [`DEAD`](liveness::DEAD).
pub(crate) mod liveness {
    discriminants! {
        u8;
        /// The captive nvim is responding normally.
        ALIVE = 0,
        /// The captive nvim has stalled (a synchronous RPC or an input batch outlasted
        /// the timeout).
        NOT_RESPONDING = 1,
        /// The captive nvim process has died (or the core is gone).
        DEAD = 2,
    }
}

/// The answer discriminants of
/// [`WolfCoreHandle::request_close_tab`](crate::WolfCoreHandle::request_close_tab), mapped from
/// [`wolf_core::CloseTabAnswer`].
///
/// The single source of truth shared with the Swift `CloseTabAnswer` in `WolfKeyMap`.
/// A shut-down core answers [`NO_ANSWER`](close_tab_answer::NO_ANSWER), the neutral
/// fallback on which the front-end closes the tab unchecked.
pub(crate) mod close_tab_answer {
    discriminants! {
        u8;
        /// The request failed or timed out, or the core is gone: close unchecked.
        NO_ANSWER = 0,
        /// The tab has unsaved changes and showed E37 or E162: nothing closes.
        REFUSED = 1,
        /// Nothing is unsaved: the tab closes on its drained `close_tab`.
        CLOSING = 2,
        /// Neovim waits on the user, so nothing was asked: the front-end keeps and raises the tab.
        WAITING = 3,
    }
}

/// The answer discriminants of
/// [`WolfCoreHandle::request_unsaved`](crate::WolfCoreHandle::request_unsaved), mapped from
/// [`wolf_core::UnsavedAnswer`].
///
/// The single source of truth shared with the Swift `UnsavedAnswer` in `WolfKeyMap`.
/// A shut-down core answers [`NO_ANSWER`](unsaved_answer::NO_ANSWER), which the
/// front-end counts as clean.
pub(crate) mod unsaved_answer {
    discriminants! {
        u8;
        /// The request failed or timed out, or the core is gone: counted as clean.
        NO_ANSWER = 0,
        /// The tab holds a modified buffer, shown or hidden.
        UNSAVED = 1,
        /// Nothing is unsaved.
        CLEAN = 2,
        /// Neovim waits on the user, so nothing was asked: the front-end keeps and raises the tab.
        WAITING = 3,
    }
}

/// The `target` discriminants of
/// [`WolfCoreHandle::open_terminal`](crate::WolfCoreHandle::open_terminal) and
/// [`WolfCoreHandle::bind_terminal`](crate::WolfCoreHandle::bind_terminal), mapped to
/// [`wolf_core::TerminalTarget`].
pub(crate) mod terminal_target {
    discriminants! {
        u8;
        /// Show the session in the window, replacing its buffer.
        WINDOW = 0,
        /// Split the window, stacked, and show the session in the new window.
        SPLIT_HORIZONTAL = 1,
        /// Split the window side by side and show the session in the new window.
        SPLIT_VERTICAL = 2,
    }
}

/// The `kind` discriminants of
/// [`WolfCoreHandle::terminal_mouse`](crate::WolfCoreHandle::terminal_mouse), mirroring
/// [`wolf_core::TerminalMouseKind`].
pub(crate) mod terminal_mouse_kind {
    discriminants! {
        u8;
        /// A button pressed.
        PRESS = 0,
        /// A button released.
        RELEASE = 1,
        /// The pointer moved, with or without a button held.
        MOTION = 2,
    }
}

/// The modifier bits of [`WolfCoreHandle::terminal_mouse`](crate::WolfCoreHandle::terminal_mouse)
/// and [`WolfCoreHandle::terminal_scroll`](crate::WolfCoreHandle::terminal_scroll)'s `mods`.
pub(crate) mod terminal_mods {
    discriminants! {
        u8;
        /// Shift, which bypasses the program's mouse tracking.
        SHIFT = 1 << 0,
        /// Control.
        CTRL = 1 << 1,
        /// Alt (Option).
        ALT = 1 << 2,
    }
}

/// The cursor-style discriminants of
/// [`FfiTerminalFrame::cursor_style`](crate::FfiTerminalFrame::cursor_style), mirroring
/// [`wolf_core::TerminalCursorStyle`].
pub(crate) mod terminal_cursor_style {
    discriminants! {
        u8;
        /// A filled block.
        BLOCK = 0,
        /// A vertical bar.
        BAR = 1,
        /// An underline.
        UNDERLINE = 2,
        /// An outlined block.
        HOLLOW = 3,
    }
}

/// The underline discriminants of
/// [`FfiTerminalCell::underline`](crate::FfiTerminalCell::underline), mirroring
/// [`wolf_core::TerminalUnderline`].
pub(crate) mod terminal_underline {
    discriminants! {
        u8;
        /// No underline.
        NONE = 0,
        /// A single line.
        SINGLE = 1,
        /// A double line.
        DOUBLE = 2,
        /// A curly line.
        CURLY = 3,
        /// A dotted line.
        DOTTED = 4,
        /// A dashed line.
        DASHED = 5,
    }
}

/// The cell-width discriminants of [`FfiTerminalCell::width`](crate::FfiTerminalCell::width),
/// mirroring [`wolf_core::TerminalCellWidth`].
pub(crate) mod terminal_cell_width {
    discriminants! {
        u8;
        /// An ordinary one-column cell.
        NARROW = 0,
        /// The first column of a wide character, holding its grapheme.
        WIDE = 1,
        /// The second column of a wide character, painted by nothing.
        SPACER_TAIL = 2,
        /// The last column of a row whose wide character wrapped to the next row.
        SPACER_HEAD = 3,
    }
}

/// The style bits of [`FfiTerminalCell::flags`](crate::FfiTerminalCell::flags).
pub(crate) mod terminal_flag {
    discriminants! {
        u8;
        /// Bold text.
        BOLD = 1 << 0,
        /// Faint (dim) text.
        FAINT = 1 << 1,
        /// Italic text.
        ITALIC = 1 << 2,
        /// Strikethrough text.
        STRIKETHROUGH = 1 << 3,
        /// The painter swaps the foreground and background.
        INVERSE = 1 << 4,
        /// The painter draws no glyph.
        INVISIBLE = 1 << 5,
        /// Blinking text.
        BLINK = 1 << 6,
    }
}

/// The [`FfiOpenItem::kind`](crate::FfiOpenItem::kind) discriminants, mirroring the variant order
/// of [`wolf_core::OpenTarget`].
pub(crate) mod open_kind {
    discriminants! {
        u8;
        /// No path: launch or activate Wolf.
        ACTIVATE = 0,
        /// An existing directory, for Open Folder.
        DIRECTORY = 1,
        /// A file, existing or not.
        FILE = 2,
    }
}

/// The [`FfiOpenItem::command`](crate::FfiOpenItem::command) discriminants: `OPEN` for an open
/// request, then [`wolf_core::WindowCommand`]'s variants in their order.
pub(crate) mod window_command {
    discriminants! {
        u8;
        /// An open request, no window command.
        OPEN = 0,
        /// `new-window`.
        NEW_WINDOW = 1,
        /// `new-tab`.
        NEW_TAB = 2,
        /// `close-window`.
        CLOSE_WINDOW = 3,
        /// `close-tab`.
        CLOSE_TAB = 4,
        /// `focus-window`.
        FOCUS_WINDOW = 5,
        /// `focus-tab`.
        FOCUS_TAB = 6,
    }
}

/// The [`FfiPaneLayout::restore`](crate::FfiPaneLayout::restore) discriminants, mirroring the
/// variant order of [`wolf_core::RestorePhase`].
pub(crate) mod restore_phase {
    discriminants! {
        u8;
        /// No restore was asked for.
        NONE = 0,
        /// The saved tab waits for the first pane, or for its rebuild.
        WAITING = 1,
        /// The tree is rebuilt, and the reopened drawer has yet to bind.
        AWAITING_DRAWER = 2,
        /// The restored zoom waits for Neovim to reach its pane.
        AWAITING_ZOOM = 3,
        /// The restore is done.
        RESTORED = 4,
        /// The restore could not run; the panes are as they were.
        FAILED = 5,
    }
}

/// The [`FfiPreviewLink::kind`](crate::FfiPreviewLink::kind) discriminants, mirroring the variant
/// order of [`wolf_core::preview::link::PreviewLink`].
pub(crate) mod preview_link_kind {
    discriminants! {
        u8;
        /// Hand the URI to the platform launcher.
        OPEN_EXTERNALLY = 0,
        /// Scroll the loaded page to the fragment.
        SCROLL_TO_FRAGMENT = 1,
        /// Repoint the pane at the path through `preview_file`.
        PREVIEW_FILE = 2,
        /// Follow nothing; the reason says why.
        REFUSE = 3,
    }
}

/// The pane-edge discriminants taken by
/// [`WolfCoreHandle::pane_move`](crate::WolfCoreHandle::pane_move) and packed into the `edge` of
/// an [`FfiDropTarget`](crate::FfiDropTarget), mirroring the variant order of
/// [`wolf_core::PaneEdge`].
pub(crate) mod pane_edge {
    discriminants! {
        u8;
        /// The left edge.
        LEFT = 0,
        /// The right edge.
        RIGHT = 1,
        /// The top edge.
        TOP = 2,
        /// The bottom edge.
        BOTTOM = 3,
    }
}

/// Every discriminant module by name, with its constants, in declaration order: what
/// [`wolf_ffi_discriminant_tables`](crate::wolf_ffi_discriminant_tables),
/// [`wolf_ffi_discriminant_names`](crate::wolf_ffi_discriminant_names) and
/// [`wolf_ffi_discriminant`](crate::wolf_ffi_discriminant) read, so that Swift checks each mirror
/// against its module.
pub(crate) const DISCRIMINANT_TABLES: &[(&str, &[(&str, u32)])] = &[
    ("kind", kind::ALL),
    ("flag", flag::ALL),
    ("packed_color", packed_color::ALL),
    ("cursor_shape", cursor_shape::ALL),
    ("appearance", appearance::ALL),
    ("intent_kind", intent_kind::ALL),
    ("command_kind", command_kind::ALL),
    ("palette_row_kind", palette_row_kind::ALL),
    ("orientation", orientation::ALL),
    ("focus_dir", focus_dir::ALL),
    ("mouse_button", mouse_button::ALL),
    ("mouse_action", mouse_action::ALL),
    ("pane_kind", pane_kind::ALL),
    ("pane_ref", pane_ref::ALL),
    ("sidebar_mode", sidebar_mode::ALL),
    ("tristate", tristate::ALL),
    ("scroll_dir", scroll_dir::ALL),
    ("liveness", liveness::ALL),
    ("close_tab_answer", close_tab_answer::ALL),
    ("unsaved_answer", unsaved_answer::ALL),
    ("terminal_target", terminal_target::ALL),
    ("terminal_mouse_kind", terminal_mouse_kind::ALL),
    ("terminal_mods", terminal_mods::ALL),
    ("terminal_cursor_style", terminal_cursor_style::ALL),
    ("terminal_underline", terminal_underline::ALL),
    ("terminal_cell_width", terminal_cell_width::ALL),
    ("terminal_flag", terminal_flag::ALL),
    ("open_kind", open_kind::ALL),
    ("window_command", window_command::ALL),
    ("restore_phase", restore_phase::ALL),
    ("preview_link_kind", preview_link_kind::ALL),
    ("pane_edge", pane_edge::ALL),
];

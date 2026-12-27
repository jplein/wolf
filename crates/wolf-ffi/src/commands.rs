//! The methods of a drained [`FfiCommand`] and of the command-palette session,
//! [`FfiCommandPalette`], and its [`FfiCommandRow`]s.

use std::cell::RefCell;

use crate::discriminants::{command_kind, palette_row_kind};
use crate::{guarded, FfiCommand, FfiCommandPalette, FfiCommandRow};
use wolf_core::{rank_palette, Command, CommandMru, PaletteRow, PaletteRowKind, PaletteWindow};

impl FfiCommand {
    /// The command kind, a `command_kind` constant.
    #[must_use]
    pub fn kind(&self) -> u8 {
        guarded(None, 0, || self.kind)
    }

    /// Packs a [`wolf_core::Command`] into the bridge-friendly discriminant from
    /// the [`command_kind`] module. The exhaustive match makes a new variant a compile
    /// error until it has a constant; a reorder is not one, and fails `tests/commands.rs`.
    pub(crate) fn from_command(command: Command) -> Self {
        let kind = match command {
            Command::NewWindow => command_kind::NEW_WINDOW,
            Command::CloseWindow => command_kind::CLOSE_WINDOW,
            Command::QuitApplication => command_kind::QUIT_APPLICATION,
            Command::HideApplication => command_kind::HIDE_APPLICATION,
            Command::MinimizeWindow => command_kind::MINIMIZE_WINDOW,
            Command::GoToFile => command_kind::GO_TO_FILE,
            Command::OpenFile => command_kind::OPEN_FILE,
            Command::OpenFolder => command_kind::OPEN_FOLDER,
            Command::ClosePane => command_kind::CLOSE_PANE,
            Command::NewBuffer => command_kind::NEW_BUFFER,
            Command::ResetFontSize => command_kind::RESET_FONT_SIZE,
            Command::IncreaseFontSize => command_kind::INCREASE_FONT_SIZE,
            Command::DecreaseFontSize => command_kind::DECREASE_FONT_SIZE,
            Command::CommandPalette => command_kind::COMMAND_PALETTE,
            Command::Copy => command_kind::COPY,
            Command::Paste => command_kind::PASTE,
            Command::BufferPicker => command_kind::BUFFER_PICKER,
            Command::NewTab => command_kind::NEW_TAB,
            Command::Preview => command_kind::PREVIEW,
            Command::Edit => command_kind::EDIT,
            Command::Terminal => command_kind::TERMINAL,
            Command::FullWidth => command_kind::FULL_WIDTH,
            Command::ToggleSidebar => command_kind::TOGGLE_SIDEBAR,
            Command::SidebarShowProject => command_kind::SIDEBAR_SHOW_PROJECT,
            Command::SearchInProject => command_kind::SEARCH_IN_PROJECT,
            Command::PreviewInOtherPane => command_kind::PREVIEW_IN_OTHER_PANE,
            Command::EditInOtherPane => command_kind::EDIT_IN_OTHER_PANE,
            Command::SplitHorizontal => command_kind::SPLIT_HORIZONTAL,
            Command::SplitVertical => command_kind::SPLIT_VERTICAL,
            Command::ZoomPane => command_kind::ZOOM_PANE,
            Command::CloseTab => command_kind::CLOSE_TAB,
            Command::NewTerminal => command_kind::NEW_TERMINAL,
            Command::ShowTerminal => command_kind::SHOW_TERMINAL,
            Command::KillTerminal => command_kind::KILL_TERMINAL,
            Command::OpenRemoteFolder => command_kind::OPEN_REMOTE_FOLDER,
            Command::Sessions => command_kind::SESSIONS,
            Command::EndSession => command_kind::END_SESSION,
            Command::RenameTerminal => command_kind::RENAME_TERMINAL,
            Command::PreviewThemeTraditional => command_kind::PREVIEW_THEME_TRADITIONAL,
            Command::PreviewThemeModern => command_kind::PREVIEW_THEME_MODERN,
            Command::PreviewThemeManuscript => command_kind::PREVIEW_THEME_MANUSCRIPT,
            Command::ToggleEditInPlace => command_kind::TOGGLE_EDIT_IN_PLACE,
        };
        Self { kind }
    }
}

impl FfiCommandPalette {
    /// The palette of a gone core: no recent folders and a disabled MRU.
    pub(crate) fn empty() -> Self {
        Self {
            recent_dirs: Vec::new(),
            windows: RefCell::new(Vec::new()),
            command_mru: CommandMru::disabled(),
        }
    }

    /// Appends one OTHER open window (the current window is excluded by the
    /// caller): `index` is the raise-target front-end window index; `cwd` is its
    /// working directory (`""` renders as "Untitled").
    pub fn add_window(&self, index: u16, cwd: String) {
        guarded(None, (), || {
            self.windows.borrow_mut().push(PaletteWindow { index, cwd })
        });
    }

    /// The top `max` ranked palette rows for `query`, each mapped into an opaque
    /// [`FfiCommandRow`].
    ///
    /// Clones the appended window list out of the `RefCell` before delegating to
    /// [`wolf_core::rank_palette`] (so the borrow is not held across the call),
    /// which assembles the static registry commands (minus CommandPalette) + the
    /// windows + the recent folders and ranks them MRU-first.
    #[must_use]
    pub fn ranked(&self, query: String, max: usize) -> Vec<FfiCommandRow> {
        guarded(None, Vec::new(), || {
            let windows = self.windows.borrow().clone();
            let mru_recent = self.command_mru.recent();
            rank_palette(&self.recent_dirs, &windows, &mru_recent, &query, max)
                .into_iter()
                .map(FfiCommandRow::from_row)
                .collect()
        })
    }

    /// Records `key` (a row's `mru_key`) into the global command MRU, so it floats
    /// to the top of a later `ranked("")`.
    pub fn record(&self, key: String) {
        guarded(None, (), || self.command_mru.record(&key));
    }
}

impl FfiCommandRow {
    /// The label shown in the palette (and ranked against the query).
    #[must_use]
    pub fn display(&self) -> String {
        guarded(None, String::new(), || self.display.clone())
    }

    /// The row kind (`palette_row_kind::STATIC_COMMAND` / `SWITCH_WINDOW` / `OPEN_RECENT`).
    #[must_use]
    pub fn row_kind(&self) -> u8 {
        guarded(None, 0, || self.row_kind)
    }

    /// For a `STATIC_COMMAND` row: the `command_kind` discriminant to dispatch; 0 for a
    /// dynamic row.
    #[must_use]
    pub fn command_kind(&self) -> u8 {
        guarded(None, 0, || self.command_kind)
    }

    /// For a SWITCH_WINDOW row: the raise-target window index; 0 otherwise.
    #[must_use]
    pub fn window_index(&self) -> u16 {
        guarded(None, 0, || self.window_index)
    }

    /// For an OPEN_RECENT row: the folder's path on its machine; `""` otherwise.
    #[must_use]
    pub fn path(&self) -> String {
        guarded(None, String::new(), || self.path.clone())
    }

    /// For an OPEN_RECENT row: the folder's machine, by the name given to `ssh`; `""` for
    /// one of this machine and for every other row. A front-end opens a row with a machine
    /// as Open Remote Folder, never as Open Folder on its path.
    #[must_use]
    pub fn machine(&self) -> String {
        guarded(None, String::new(), || self.machine.clone())
    }

    /// The opaque MRU key handed back to [`FfiCommandPalette::record`] on
    /// activation.
    #[must_use]
    pub fn mru_key(&self) -> String {
        guarded(None, String::new(), || self.mru_key.clone())
    }

    /// Projects a [`wolf_core::PaletteRow`] into the bridge-friendly flat row,
    /// packing the discriminants from the [`palette_row_kind`] / [`command_kind`]
    /// modules (the latter reused via [`FfiCommand::from_command`] for a single
    /// source of truth). A row carries 0 / `""` in the fields its kind does not use.
    fn from_row(row: PaletteRow) -> Self {
        let row_kind = match row.kind {
            PaletteRowKind::Static => palette_row_kind::STATIC_COMMAND,
            PaletteRowKind::SwitchWindow => palette_row_kind::SWITCH_WINDOW,
            PaletteRowKind::OpenRecent => palette_row_kind::OPEN_RECENT,
        };
        let command_kind = row
            .command
            .map_or(0, |c| FfiCommand::from_command(c).kind());
        let path = row
            .path
            .as_ref()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        Self {
            display: row.display,
            row_kind,
            command_kind,
            window_index: row.window_index.unwrap_or(0),
            path,
            machine: row.machine.unwrap_or_default(),
            mru_key: row.mru_key,
        }
    }
}

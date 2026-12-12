//! The methods of a terminal session's published frame, [`FfiTerminalFrame`], and its
//! [`FfiTerminalCell`]s, and of a terminal list row, [`FfiTerminalInfo`].

use crate::discriminants::{
    terminal_cell_width, terminal_cursor_style, terminal_flag, terminal_underline,
};
use crate::{guarded, FfiColor, FfiTerminalCell, FfiTerminalFrame, FfiTerminalInfo};
use wolf_core::{
    TerminalCell, TerminalCellWidth, TerminalCursor, TerminalCursorStyle, TerminalInfo,
    TerminalUnderline,
};

impl FfiTerminalInfo {
    /// The terminal's id.
    #[must_use]
    pub fn id(&self) -> u64 {
        guarded(None, 0, || self.id)
    }

    /// The basename of the terminal's program, such as `zsh`.
    #[must_use]
    pub fn program(&self) -> String {
        guarded(None, String::new(), || self.program.clone())
    }

    /// The terminal's name, the one a person gave it else its default, such as `zsh (2)`.
    #[must_use]
    pub fn name(&self) -> String {
        guarded(None, String::new(), || self.name.clone())
    }

    /// The directory its shell is in; empty when unknown.
    #[must_use]
    pub fn cwd(&self) -> String {
        guarded(None, String::new(), || self.cwd.clone())
    }

    /// Whether a program other than the shell holds the pty's foreground.
    #[must_use]
    pub fn running(&self) -> bool {
        guarded(None, false, || self.running)
    }

    /// The window showing it; `0` while it is hidden.
    #[must_use]
    pub fn win(&self) -> i64 {
        guarded(None, 0, || self.win)
    }

    /// Whether the window showing it is the drawer.
    #[must_use]
    pub fn in_drawer(&self) -> bool {
        guarded(None, false, || self.in_drawer)
    }

    /// Projects one of core's list rows.
    pub(crate) fn from_info(info: TerminalInfo) -> Self {
        Self {
            id: info.id.0,
            program: info.program,
            name: info.name,
            cwd: info
                .cwd
                .map(|cwd| cwd.to_string_lossy().into_owned())
                .unwrap_or_default(),
            running: info.running,
            win: info.win.unwrap_or(0),
            in_drawer: info.in_drawer,
        }
    }
}

impl FfiTerminalFrame {
    /// The frame's version, monotonic per session; `0` for the empty frame.
    #[must_use]
    pub fn version(&self) -> u64 {
        guarded(None, 0, || self.frame.as_ref().map_or(0, |f| f.version))
    }

    /// The width in cells.
    #[must_use]
    pub fn cols(&self) -> u16 {
        guarded(None, 0, || self.frame.as_ref().map_or(0, |f| f.cols))
    }

    /// The height in cells.
    #[must_use]
    pub fn rows(&self) -> u16 {
        guarded(None, 0, || self.frame.as_ref().map_or(0, |f| f.rows))
    }

    /// The frame version at which row `row` last changed.
    #[must_use]
    pub fn row_version(&self, row: u16) -> u64 {
        guarded(None, 0, || {
            self.frame
                .as_ref()
                .and_then(|f| f.row_versions.get(usize::from(row)).copied())
                .unwrap_or(0)
        })
    }

    /// Row `row`'s cells, left to right; empty out of range.
    #[must_use]
    pub fn row_cells(&self, row: u16) -> Vec<FfiTerminalCell> {
        guarded(None, Vec::new(), || {
            let Some(f) = self.frame.as_ref().filter(|f| row < f.rows) else {
                return Vec::new();
            };
            f.row_cells
                .get(usize::from(row))
                .map(|cells| cells.iter().map(FfiTerminalCell::from_cell).collect())
                .unwrap_or_default()
        })
    }

    /// Row `row`'s selected columns, inclusive.
    fn selection(&self, row: u16) -> Option<(u16, u16)> {
        self.frame
            .as_ref()
            .and_then(|f| f.selection.get(usize::from(row)).copied().flatten())
    }

    /// Whether row `row` has selected columns.
    #[must_use]
    pub fn row_has_selection(&self, row: u16) -> bool {
        guarded(None, false, || self.selection(row).is_some())
    }

    /// Row `row`'s first selected column.
    #[must_use]
    pub fn row_selection_start(&self, row: u16) -> u16 {
        guarded(None, 0, || {
            self.selection(row).map_or(0, |(start, _)| start)
        })
    }

    /// Row `row`'s last selected column, inclusive.
    #[must_use]
    pub fn row_selection_end(&self, row: u16) -> u16 {
        guarded(None, 0, || self.selection(row).map_or(0, |(_, end)| end))
    }

    /// The cursor, `None` while it is scrolled out of view.
    fn cursor(&self) -> Option<TerminalCursor> {
        self.frame.as_ref().and_then(|f| f.cursor)
    }

    /// Whether the frame has a cursor; `false` while it is scrolled out of view.
    #[must_use]
    pub fn has_cursor(&self) -> bool {
        guarded(None, false, || self.cursor().is_some())
    }

    /// The cursor's column.
    #[must_use]
    pub fn cursor_col(&self) -> u16 {
        guarded(None, 0, || self.cursor().map_or(0, |c| c.col))
    }

    /// The cursor's row.
    #[must_use]
    pub fn cursor_row(&self) -> u16 {
        guarded(None, 0, || self.cursor().map_or(0, |c| c.row))
    }

    /// Whether the program shows the cursor.
    #[must_use]
    pub fn cursor_visible(&self) -> bool {
        guarded(None, false, || self.cursor().is_some_and(|c| c.visible))
    }

    /// Whether the cursor blinks.
    #[must_use]
    pub fn cursor_blinking(&self) -> bool {
        guarded(None, false, || self.cursor().is_some_and(|c| c.blinking))
    }

    /// The cursor's [`terminal_cursor_style`] discriminant.
    #[must_use]
    pub fn cursor_style(&self) -> u8 {
        guarded(None, terminal_cursor_style::BLOCK, || {
            self.cursor()
                .map_or(terminal_cursor_style::BLOCK, |c| match c.style {
                    TerminalCursorStyle::Block => terminal_cursor_style::BLOCK,
                    TerminalCursorStyle::Bar => terminal_cursor_style::BAR,
                    TerminalCursorStyle::Underline => terminal_cursor_style::UNDERLINE,
                    TerminalCursorStyle::BlockHollow => terminal_cursor_style::HOLLOW,
                })
        })
    }

    /// The default foreground; unset only for the empty frame.
    #[must_use]
    pub fn default_fg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || {
            FfiColor::from_opt(self.frame.as_ref().map(|f| f.default_fg))
        })
    }

    /// The default background; unset only for the empty frame.
    #[must_use]
    pub fn default_bg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || {
            FfiColor::from_opt(self.frame.as_ref().map(|f| f.default_bg))
        })
    }

    /// The cursor colour; unset when the editor sets none.
    #[must_use]
    pub fn cursor_color(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || {
            FfiColor::from_opt(self.frame.as_ref().and_then(|f| f.cursor_color))
        })
    }

    /// The scrollable area's height in rows.
    #[must_use]
    pub fn scrollbar_total(&self) -> u64 {
        guarded(None, 0, || {
            self.frame.as_ref().map_or(0, |f| f.scrollbar.total)
        })
    }

    /// The viewport's first row; `total - len` at the bottom.
    #[must_use]
    pub fn scrollbar_offset(&self) -> u64 {
        guarded(None, 0, || {
            self.frame.as_ref().map_or(0, |f| f.scrollbar.offset)
        })
    }

    /// The viewport's height in rows.
    #[must_use]
    pub fn scrollbar_len(&self) -> u64 {
        guarded(None, 0, || {
            self.frame.as_ref().map_or(0, |f| f.scrollbar.len)
        })
    }

    /// Whether the program tracks the mouse.
    #[must_use]
    pub fn mouse_tracking(&self) -> bool {
        guarded(None, false, || {
            self.frame.as_ref().is_some_and(|f| f.mouse_tracking)
        })
    }

    /// The title the program set.
    #[must_use]
    pub fn title(&self) -> String {
        guarded(None, String::new(), || {
            self.frame
                .as_ref()
                .map(|f| f.title.clone())
                .unwrap_or_default()
        })
    }

    /// The directory the shell last reported; empty for none.
    #[must_use]
    pub fn pwd(&self) -> String {
        guarded(None, String::new(), || {
            self.frame
                .as_ref()
                .and_then(|f| f.pwd.as_ref())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
    }

    /// The basename of the session's program, such as `zsh`.
    #[must_use]
    pub fn shell(&self) -> String {
        guarded(None, String::new(), || {
            self.frame
                .as_ref()
                .map(|f| f.shell.clone())
                .unwrap_or_default()
        })
    }

    /// Whether the session's program has exited.
    #[must_use]
    pub fn has_exited(&self) -> bool {
        guarded(None, false, || {
            self.frame.as_ref().is_some_and(|f| f.exited.is_some())
        })
    }

    /// The exit code, or 128 plus the signal for a signal death; `0` while running.
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        guarded(None, 0, || {
            self.frame.as_ref().and_then(|f| f.exited).unwrap_or(0)
        })
    }
}

impl FfiTerminalCell {
    /// The grapheme cluster; empty for an empty cell or a spacer.
    #[must_use]
    pub fn text(&self) -> String {
        guarded(None, String::new(), || self.text.clone())
    }

    /// The foreground, unset for the frame's default. Not swapped for inverse.
    #[must_use]
    pub fn fg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.fg))
    }

    /// The background, unset for the frame's default. Not swapped for inverse.
    #[must_use]
    pub fn bg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.bg))
    }

    /// The [`terminal_flag`] bits.
    #[must_use]
    pub fn flags(&self) -> u8 {
        guarded(None, 0, || self.flags)
    }

    /// The [`terminal_underline`] discriminant.
    #[must_use]
    pub fn underline(&self) -> u8 {
        guarded(None, 0, || self.underline)
    }

    /// The [`terminal_cell_width`] discriminant.
    #[must_use]
    pub fn width(&self) -> u8 {
        guarded(None, 0, || self.width)
    }

    /// Packs one of core's cells.
    fn from_cell(cell: &TerminalCell) -> Self {
        let bits = [
            (cell.bold, terminal_flag::BOLD),
            (cell.faint, terminal_flag::FAINT),
            (cell.italic, terminal_flag::ITALIC),
            (cell.strikethrough, terminal_flag::STRIKETHROUGH),
            (cell.inverse, terminal_flag::INVERSE),
            (cell.invisible, terminal_flag::INVISIBLE),
            (cell.blink, terminal_flag::BLINK),
        ];
        Self {
            text: cell.text.clone(),
            fg: cell.fg,
            bg: cell.bg,
            flags: bits
                .iter()
                .filter(|(on, _)| *on)
                .fold(0, |acc, (_, bit)| acc | bit),
            underline: match cell.underline {
                TerminalUnderline::None => terminal_underline::NONE,
                TerminalUnderline::Single => terminal_underline::SINGLE,
                TerminalUnderline::Double => terminal_underline::DOUBLE,
                TerminalUnderline::Curly => terminal_underline::CURLY,
                TerminalUnderline::Dotted => terminal_underline::DOTTED,
                TerminalUnderline::Dashed => terminal_underline::DASHED,
            },
            width: match cell.width {
                TerminalCellWidth::Narrow => terminal_cell_width::NARROW,
                TerminalCellWidth::Wide => terminal_cell_width::WIDE,
                TerminalCellWidth::SpacerTail => terminal_cell_width::SPACER_TAIL,
                TerminalCellWidth::SpacerHead => terminal_cell_width::SPACER_HEAD,
            },
        }
    }
}

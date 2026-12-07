//! The methods of the native command line, [`FfiCmdline`], and of the completion popup,
//! [`FfiPum`], and its [`FfiPumItem`]s.

use crate::{clamp_u32, guarded, FfiCmdline, FfiPum, FfiPumItem};
use wolf_core::{Cmdline, Pum};

impl FfiCmdline {
    /// Whether a command line is currently showing.
    #[must_use]
    pub fn active(&self) -> bool {
        guarded(None, false, || self.active)
    }

    /// The first character of the command line (`:` / `/` / `?`), or `""`.
    #[must_use]
    pub fn firstc(&self) -> String {
        guarded(None, String::new(), || self.firstc.clone())
    }

    /// The prompt string for an input prompt (`input()`), or `""`.
    #[must_use]
    pub fn prompt(&self) -> String {
        guarded(None, String::new(), || self.prompt.clone())
    }

    /// The command-line text (content chunks flattened; without the `firstc`).
    #[must_use]
    pub fn text(&self) -> String {
        guarded(None, String::new(), || self.text.clone())
    }

    /// The cursor position, as a BYTE offset into [`text`](Self::text).
    #[must_use]
    pub fn pos(&self) -> u32 {
        guarded(None, 0, || self.pos)
    }

    /// The indent (from a continued `:function` block); usually 0.
    #[must_use]
    pub fn indent(&self) -> u32 {
        guarded(None, 0, || self.indent)
    }

    /// The command-line recursion level (1 for a top-level command line).
    #[must_use]
    pub fn level(&self) -> u32 {
        guarded(None, 0, || self.level)
    }

    /// The inactive default, used when no command line shows or the core is gone.
    pub(crate) fn empty() -> Self {
        Self {
            active: false,
            firstc: String::new(),
            prompt: String::new(),
            text: String::new(),
            pos: 0,
            indent: 0,
            level: 0,
        }
    }

    /// Projects a [`wolf_core::Cmdline`] into the opaque bridge type, flattening
    /// its content chunks to a single text String.
    pub(crate) fn from_cmdline(cmdline: &Cmdline) -> Self {
        Self {
            active: cmdline.active,
            firstc: cmdline.firstc.clone(),
            prompt: cmdline.prompt.clone(),
            text: cmdline.text(),
            pos: clamp_u32(cmdline.pos),
            indent: clamp_u32(cmdline.indent),
            level: cmdline.level,
        }
    }
}

impl FfiPum {
    /// Whether the completion popup is currently showing.
    #[must_use]
    pub fn visible(&self) -> bool {
        guarded(None, false, || self.visible)
    }

    /// The selected item index, or `-1` for none.
    #[must_use]
    pub fn selected(&self) -> i64 {
        guarded(None, -1, || self.selected)
    }

    /// The anchor grid (`-1` = anchored to the command line).
    #[must_use]
    pub fn anchor_grid(&self) -> i64 {
        guarded(None, 0, || self.anchor_grid)
    }

    /// The anchor row.
    #[must_use]
    pub fn anchor_row(&self) -> i64 {
        guarded(None, 0, || self.anchor_row)
    }

    /// The anchor column (a BYTE offset into the cmdline text when
    /// `anchor_grid == -1`).
    #[must_use]
    pub fn anchor_col(&self) -> i64 {
        guarded(None, 0, || self.anchor_col)
    }

    /// The completion items.
    #[must_use]
    pub fn items(&self) -> Vec<FfiPumItem> {
        guarded(None, Vec::new(), || self.items.clone())
    }

    /// The hidden default, used when the popup is hidden or the core is gone.
    pub(crate) fn empty() -> Self {
        Self {
            visible: false,
            selected: -1,
            anchor_grid: 0,
            anchor_row: 0,
            anchor_col: 0,
            items: Vec::new(),
        }
    }

    /// Projects a [`wolf_core::Pum`] into the opaque bridge type.
    pub(crate) fn from_pum(pum: &Pum) -> Self {
        Self {
            visible: pum.visible,
            selected: pum.selected,
            anchor_grid: pum.grid,
            anchor_row: pum.row,
            anchor_col: pum.col,
            items: pum.items.iter().map(FfiPumItem::from_item).collect(),
        }
    }
}

impl FfiPumItem {
    /// The completion word (the primary label shown + inserted).
    #[must_use]
    pub fn word(&self) -> String {
        guarded(None, String::new(), || self.word.clone())
    }

    /// The single-letter kind hint (`f`, `v`, ...), or `""`.
    #[must_use]
    pub fn kind(&self) -> String {
        guarded(None, String::new(), || self.kind.clone())
    }

    /// Extra menu text, or `""`.
    #[must_use]
    pub fn menu(&self) -> String {
        guarded(None, String::new(), || self.menu.clone())
    }

    /// Documentation / preview text, or `""`.
    #[must_use]
    pub fn info(&self) -> String {
        guarded(None, String::new(), || self.info.clone())
    }

    /// Projects a [`wolf_core::PumItem`] into the opaque bridge type.
    fn from_item(item: &wolf_core::PumItem) -> Self {
        Self {
            word: item.word.clone(),
            kind: item.kind.clone(),
            menu: item.menu.clone(),
            info: item.info.clone(),
        }
    }
}

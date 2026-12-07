//! The methods of the per-window and per-pane readers [`FfiLayoutIntent`], [`FfiWinInfo`],
//! [`FfiPaneStatus`], [`FfiWinBuffer`], [`FfiWindowCursor`] and [`FfiOpenFiles`].

use crate::discriminants::{focus_dir, intent_kind, orientation};
use crate::{
    guarded, FfiLayoutIntent, FfiOpenFiles, FfiPaneStatus, FfiWinBuffer, FfiWinInfo,
    FfiWindowCursor,
};
use wolf_core::{FocusDir, LayoutIntent, PaneStatus, SplitOrientation, TabFiles, WinInfo};

impl FfiLayoutIntent {
    /// The intent kind (`intent_kind::SPLIT` / `FOCUS_DIR` / `DRAWER_OPEN`).
    #[must_use]
    pub fn kind(&self) -> u8 {
        guarded(None, 0, || self.kind)
    }

    /// For a SPLIT: the orientation (`orientation::HORIZONTAL` / `VERTICAL`); 0 for
    /// a FOCUS_DIR / DRAWER_OPEN.
    #[must_use]
    pub fn orientation(&self) -> u8 {
        guarded(None, 0, || self.orientation)
    }

    /// For a FOCUS_DIR: the direction (`focus_dir::LEFT` / `RIGHT` / `UP` /
    /// `DOWN`); 0 for a SPLIT / DRAWER_OPEN.
    #[must_use]
    pub fn dir(&self) -> u8 {
        guarded(None, 0, || self.dir)
    }

    /// The origin window handle (current before the split / when the chord fired);
    /// 0 for a DRAWER_OPEN.
    #[must_use]
    pub fn from(&self) -> i64 {
        guarded(None, 0, || self.from)
    }

    /// For a SPLIT: the new window handle; for a DRAWER_OPEN: the new drawer window
    /// handle; 0 for a FOCUS_DIR.
    #[must_use]
    pub fn win(&self) -> i64 {
        guarded(None, 0, || self.win)
    }

    /// Flattens a [`wolf_core::LayoutIntent`] into the bridge-friendly tagged
    /// struct, packing the discriminants from the [`intent_kind`] / [`orientation`]
    /// / [`focus_dir`] modules.
    pub(crate) fn from_intent(intent: LayoutIntent) -> Self {
        match intent {
            LayoutIntent::Split {
                orientation: o,
                from,
                win,
            } => Self {
                kind: intent_kind::SPLIT,
                orientation: match o {
                    SplitOrientation::Horizontal => orientation::HORIZONTAL,
                    SplitOrientation::Vertical => orientation::VERTICAL,
                },
                dir: 0,
                from,
                win,
            },
            LayoutIntent::FocusDir { dir, from } => Self {
                kind: intent_kind::FOCUS_DIR,
                orientation: 0,
                dir: match dir {
                    FocusDir::Left => focus_dir::LEFT,
                    FocusDir::Right => focus_dir::RIGHT,
                    FocusDir::Up => focus_dir::UP,
                    FocusDir::Down => focus_dir::DOWN,
                },
                from,
                win: 0,
            },
            LayoutIntent::DrawerOpen { win } => Self {
                kind: intent_kind::DRAWER_OPEN,
                orientation: 0,
                dir: 0,
                from: 0,
                win,
            },
        }
    }
}

impl FfiWinInfo {
    /// The grid id this window draws into (`>= 2` for editor windows).
    #[must_use]
    pub fn grid(&self) -> u64 {
        guarded(None, 0, || self.grid)
    }

    /// The Neovim window handle, as an `i64`.
    #[must_use]
    pub fn win(&self) -> i64 {
        guarded(None, 0, || self.win)
    }

    /// Whether the window is currently hidden.
    #[must_use]
    pub fn hidden(&self) -> bool {
        guarded(None, false, || self.hidden)
    }

    /// Projects a [`wolf_core::WinInfo`]'s pane-relevant fields.
    pub(crate) fn from_win_info(info: &WinInfo) -> Self {
        Self {
            grid: info.grid,
            win: info.win,
            hidden: info.hidden,
        }
    }
}

impl FfiOpenFiles {
    /// The tabpage's active buffer's absolute path, or `""` for an unnamed buffer.
    #[must_use]
    pub fn active_path(&self) -> String {
        guarded(None, String::new(), || self.active.clone())
    }

    /// The instance-global buflisted file-backed buffer paths (absolute) — the
    /// same list in every tabpage's entry, not the tabpage's own windows.
    #[must_use]
    pub fn files(&self) -> Vec<String> {
        guarded(None, Vec::new(), || self.files.clone())
    }

    /// Projects an optional [`wolf_core::TabFiles`] into the opaque bridge type
    /// (an empty-backed value for `None` — a gone core or unknown tabpage).
    pub(crate) fn from_tab_files(mirror: Option<TabFiles>) -> Self {
        match mirror {
            Some(tf) => Self {
                active: tf
                    .active
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                files: tf
                    .files
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            },
            None => Self {
                active: String::new(),
                files: Vec::new(),
            },
        }
    }
}

impl FfiPaneStatus {
    /// The pane's [`PaneStatus::filename`].
    #[must_use]
    pub fn filename(&self) -> String {
        guarded(None, wolf_core::NO_NAME.to_string(), || {
            self.filename.clone()
        })
    }

    /// The pane's [`PaneStatus::display_path`].
    #[must_use]
    pub fn display_path(&self) -> String {
        guarded(None, String::new(), || self.display_path.clone())
    }

    /// The buffer's raw ABSOLUTE path (never relativized; empty for an unnamed
    /// buffer). The macOS front-end persists it as a pane-layout leaf path.
    #[must_use]
    pub fn abs_path(&self) -> String {
        guarded(None, String::new(), || self.abs_path.clone())
    }

    /// The empty-status fallback (`[No Name]` filename, empty display + abs path),
    /// used when the core has been shut down.
    pub(crate) fn empty() -> Self {
        Self::from_pane_status(PaneStatus {
            filename: wolf_core::NO_NAME.to_string(),
            display_path: String::new(),
            abs_path: String::new(),
        })
    }

    /// Projects a [`wolf_core::PaneStatus`] into the opaque bridge type.
    pub(crate) fn from_pane_status(status: PaneStatus) -> Self {
        Self {
            filename: status.filename,
            display_path: status.display_path,
            abs_path: status.abs_path,
        }
    }
}

impl FfiWinBuffer {
    /// Whether core's `win_buffers` map has the window.
    #[must_use]
    pub fn reported(&self) -> bool {
        guarded(None, false, || self.reported)
    }

    /// The buffer's absolute, canonical path; empty for an unnamed buffer and when
    /// the window is not reported.
    #[must_use]
    pub fn abs_path(&self) -> String {
        guarded(None, String::new(), || self.abs_path.clone())
    }

    /// The id of the terminal session the window shows, which makes its pane a terminal
    /// pane; `0` for none and when the window is not reported.
    #[must_use]
    pub fn terminal(&self) -> u64 {
        guarded(None, 0, || self.terminal)
    }

    /// The answer for an unknown window or a shut-down core.
    pub(crate) fn unreported() -> Self {
        Self {
            reported: false,
            abs_path: String::new(),
            terminal: 0,
        }
    }
}

impl FfiWindowCursor {
    /// Whether the window was found; every other field is `0` when not.
    #[must_use]
    pub fn found(&self) -> bool {
        guarded(None, false, || self.found)
    }

    /// The 1-based cursor line.
    #[must_use]
    pub fn line(&self) -> u32 {
        guarded(None, 0, || self.line)
    }

    /// The 0-based byte column of the cursor.
    #[must_use]
    pub fn col(&self) -> u32 {
        guarded(None, 0, || self.col)
    }

    /// The 1-based first visible line.
    #[must_use]
    pub fn top_line(&self) -> u32 {
        guarded(None, 0, || self.top_line)
    }
}

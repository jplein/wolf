//! The methods of [`FfiHistoryEntry`], one History-menu row.

use crate::{guarded, FfiHistoryEntry};

impl FfiHistoryEntry {
    /// The disambiguated menu label (e.g. `"bar/README.md"`,
    /// `"Preview: alpha.md"`, `"Terminal 2"`). Already home-abbreviated to `~`;
    /// the front-end draws it verbatim.
    #[must_use]
    pub fn display(&self) -> String {
        guarded(None, String::new(), || self.display.clone())
    }

    /// The STACK index to hand back to
    /// [`WolfCoreHandle::history_jump`](crate::WolfCoreHandle::history_jump). For the
    /// checkmarked row this is the CURSOR's own index, so clicking it is a no-op.
    #[must_use]
    pub fn index(&self) -> u32 {
        guarded(None, 0, || self.index)
    }

    /// Whether this row draws the checkmark. At most one row per menu, and NONE
    /// when the cursor's target fell outside the 10-distinct-row cap.
    #[must_use]
    pub fn is_current(&self) -> bool {
        guarded(None, false, || self.is_current)
    }

    /// Projects one [`wolf_core::MenuRow`] into the bridge-friendly flat row.
    ///
    /// The `usize` stack index narrows via `u32::try_from` (never `as`, per
    /// `clippy::cast_possible_truncation`); an index that cannot fit — impossible,
    /// the stack is capped at 100 — degrades to `0`.
    pub(crate) fn from_menu_row(row: wolf_core::MenuRow) -> Self {
        Self {
            display: row.display,
            index: u32::try_from(row.index).unwrap_or(0),
            is_current: row.is_current,
        }
    }
}

//! The methods of the buffer-picker session, [`FfiBufferPicker`], and its [`FfiBufferRow`]s.

use crate::{guarded, FfiBufferPicker, FfiBufferRow};
use wolf_core::{rank_buffers, BufferRow};

impl FfiBufferPicker {
    /// The picker of a gone core, which lists no buffers.
    pub(crate) fn empty() -> Self {
        Self {
            buffers: Vec::new(),
            cwd: None,
        }
    }

    /// The top `max` ranked buffer rows for `query`, each mapped into an opaque
    /// [`FfiBufferRow`].
    ///
    /// Delegates to [`wolf_core::rank_buffers`], which MRU-orders the buffers
    /// (greatest use stamp first) and ranks them best-first for the query.
    #[must_use]
    pub fn ranked(&self, query: String, max: usize) -> Vec<FfiBufferRow> {
        guarded(None, Vec::new(), || {
            rank_buffers(&self.buffers, self.cwd.as_deref(), &query, max)
                .into_iter()
                .map(FfiBufferRow::from_row)
                .collect()
        })
    }
}

impl FfiBufferRow {
    /// The Neovim buffer handle to switch to (passed to
    /// [`WolfCoreHandle::switch_buffer`](crate::WolfCoreHandle::switch_buffer)).
    #[must_use]
    pub fn bufnr(&self) -> i64 {
        guarded(None, 0, || self.bufnr)
    }

    /// The cwd-relative (or absolute / `[No Name]`) display label, also the string
    /// ranked against the query.
    #[must_use]
    pub fn display(&self) -> String {
        guarded(None, String::new(), || self.display.clone())
    }

    /// Whether the buffer has unsaved modifications (for the row chrome).
    #[must_use]
    pub fn modified(&self) -> bool {
        guarded(None, false, || self.modified)
    }

    /// Projects a [`wolf_core::BufferRow`] into the bridge-friendly flat row.
    fn from_row(row: BufferRow) -> Self {
        Self {
            bufnr: row.bufnr,
            display: row.display,
            modified: row.modified,
        }
    }
}

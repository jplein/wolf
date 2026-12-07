//! The methods of the sidebar content search, [`FfiSearch`], and its [`FfiSearchProjection`].

use crate::{guarded, FfiSearch, FfiSearchProjection};
use wolf_core::SearchProjection;

impl FfiSearch {
    /// The current content-search snapshot version, or 0 when no session backs
    /// this handle. Live snapshots start at `version = 1`, so 0 uniquely marks an
    /// absent session; the panel's refresh gate reloads only when this advances.
    #[must_use]
    pub fn version(&self) -> u64 {
        guarded(None, 0, || {
            self.search.as_ref().map_or(0, |s| s.read().version)
        })
    }

    /// Core's [`SearchSession::projection`](wolf_core::SearchSession::projection)
    /// of the latest snapshot at `budget` characters, flattened into columns; empty when no
    /// session backs this handle.
    #[must_use]
    pub fn projection(&self, budget: u32) -> FfiSearchProjection {
        guarded(None, FfiSearchProjection::default(), || {
            self.search
                .as_ref()
                .map_or_else(FfiSearchProjection::default, |s| {
                    FfiSearchProjection::of(&s.projection(budget as usize))
                })
        })
    }
}

impl FfiSearchProjection {
    fn of(projection: &SearchProjection) -> FfiSearchProjection {
        let mut flat = FfiSearchProjection::default();
        for file in &projection.files {
            flat.push_text(&file.label);
            flat.push_text(&file.abs_path.to_string_lossy());
            flat.file_line_counts.push(file.lines.len() as u32);
            for line in &file.lines {
                flat.push_text(&line.window.text);
                flat.line_numbers.push(line.line_number);
                flat.line_columns.push(line.column);
                flat.truncated_left.push(line.window.truncated_left);
                flat.truncated_right.push(line.window.truncated_right);
                flat.range_counts.push(line.window.ranges.len() as u32);
                for &(start, end) in &line.window.ranges {
                    flat.range_starts.push(start);
                    flat.range_ends.push(end);
                }
            }
        }
        flat.notice = projection.notice().unwrap_or_default();
        flat
    }

    fn push_text(&mut self, text: &str) {
        self.text.push_str(text);
        self.text_ends.push(self.text.len() as u32);
    }

    /// Every string the rows draw, in row order: each file's label, then its
    /// absolute path, then the display text of each of its line rows.
    #[must_use]
    pub fn text(&self) -> String {
        guarded(None, String::new(), || self.text.clone())
    }

    /// Each string's end byte offset in [`text`](Self::text); a string starts where
    /// the previous one ends.
    #[must_use]
    pub fn text_ends(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.text_ends.clone())
    }

    /// The number of line rows under each file row.
    #[must_use]
    pub fn file_line_counts(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.file_line_counts.clone())
    }

    /// Per line row, the 1-based line number of the match.
    #[must_use]
    pub fn line_numbers(&self) -> Vec<u64> {
        guarded(None, Vec::new(), || self.line_numbers.clone())
    }

    /// Per line row, the 0-based byte column of the first submatch in the file's
    /// line (for `open_at`, not an offset into the display text).
    #[must_use]
    pub fn line_columns(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.line_columns.clone())
    }

    /// Per line row, whether context was hidden left of the window.
    #[must_use]
    pub fn truncated_left(&self) -> Vec<bool> {
        guarded(None, Vec::new(), || self.truncated_left.clone())
    }

    /// Per line row, whether context was hidden right of the window.
    #[must_use]
    pub fn truncated_right(&self) -> Vec<bool> {
        guarded(None, Vec::new(), || self.truncated_right.clone())
    }

    /// Per line row, how many of the flattened ranges are its own.
    #[must_use]
    pub fn range_counts(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.range_counts.clone())
    }

    /// The bold ranges' start byte offsets, flattened in row order, each into its
    /// row's display text.
    #[must_use]
    pub fn range_starts(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.range_starts.clone())
    }

    /// The bold ranges' end byte offsets, parallel to
    /// [`range_starts`](Self::range_starts).
    #[must_use]
    pub fn range_ends(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.range_ends.clone())
    }

    /// [`SearchProjection::notice`], or `""` when it is `None`.
    #[must_use]
    pub fn notice(&self) -> String {
        guarded(None, String::new(), || self.notice.clone())
    }
}

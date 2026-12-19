//! How the page of an edit pane that edits in place follows its cursor: which `wl-{L}-{C}`
//! markers name the cursor, the script that scrolls the page to the first that resolves, and when
//! a page owes that scroll.
//!
//! Core puts a marker at each source line, and at each [`MARKER_COLUMN_STRIDE`] characters of a
//! longer one (`wolf_core::markdown`). [`follow_js`] scrolls only when the cursor's marker leaves a
//! comfort band at the viewport's edges, so the page holds still while the cursor moves inside it.
//!
//! Data in, data out, so it runs in the fast unit suite. Whether WebKitGTK scrolls as the script
//! says is the edit-in-place page smokes' question.

use wolf_core::{MarkdownCursor, MARKER_COLUMN_STRIDE};

/// The least comfort band at each edge of the viewport, in CSS pixels: two rows of the page's
/// baseline grid.
pub const MIN_EDGE_THRESHOLD_PX: f64 = 48.0;

/// The comfort band as a fraction of the viewport's height, where that exceeds
/// [`MIN_EDGE_THRESHOLD_PX`].
pub const EDGE_THRESHOLD_FRACTION: f64 = 0.15;

/// The most of the viewport's height the comfort band takes, so a short viewport keeps a band
/// between its edges.
pub const MAX_EDGE_THRESHOLD_FRACTION: f64 = 0.35;

/// Where a scroll puts the cursor's marker, as a fraction of the viewport's height from its top:
/// above the middle, since typing moves the cursor down.
pub const REST_POSITION_FRACTION: f64 = 0.33;

/// How far above the cursor's line the script looks for a line marker when the page holds none
/// of the cursor's, as when the line is newer than the body the page shows.
pub const MAX_ANCHOR_SCAN_LINES: u32 = 200;

/// The ids of the markers that name `cursor`, in the order the page tries them: the marker at or
/// before its column on its line, then its line's own, once when the two are one. None for the
/// cursor-unknown sentinel, line `0`.
#[must_use]
pub fn anchor_ids(cursor: MarkdownCursor) -> Vec<String> {
    if cursor.line == 0 {
        return Vec::new();
    }
    let column = usize::try_from(cursor.col)
        .map_or(0, |col| col / MARKER_COLUMN_STRIDE * MARKER_COLUMN_STRIDE);
    let line_marker = format!("wl-{}-0", cursor.line);
    if column == 0 {
        return vec![line_marker];
    }
    vec![format!("wl-{}-{column}", cursor.line), line_marker]
}

/// Whether a page owes a scroll to `cursor`: it is known, and it is not `followed`, the cursor the
/// page last scrolled to or scrolls to once its load finishes.
#[must_use]
pub fn follow_due(cursor: MarkdownCursor, followed: Option<MarkdownCursor>) -> bool {
    cursor.line != 0 && followed != Some(cursor)
}

/// The script that scrolls the page to `cursor`, or `None` for the cursor-unknown sentinel.
///
/// Its marker is the first of [`anchor_ids`] the page holds, else the nearest line marker above
/// the cursor's line within [`MAX_ANCHOR_SCAN_LINES`], else the last line marker in document
/// order whose line is at or above the cursor's; with none, the script scrolls nothing. The
/// sweep reads line markers alone, `data-col="0"`, since only they are in ascending document
/// order: a column marker sits inside its block, after a later line's marker.
///
/// The comfort band at each edge is [`EDGE_THRESHOLD_FRACTION`] of the viewport's height, at
/// least [`MIN_EDGE_THRESHOLD_PX`] and at most [`MAX_EDGE_THRESHOLD_FRACTION`] of it. A marker
/// outside it is scrolled to [`REST_POSITION_FRACTION`] of the height, at once and not smoothly.
#[must_use]
pub fn follow_js(cursor: MarkdownCursor) -> Option<String> {
    let ids = anchor_ids(cursor);
    if ids.is_empty() {
        return None;
    }
    let ids = serde_json::to_string(&ids).ok()?;
    let line = cursor.line;
    Some(format!(
        "(function () {{ \
           var line = {line}, ids = {ids}, el = null, i; \
           for (i = 0; !el && i < ids.length; i++) {{ el = document.getElementById(ids[i]); }} \
           for (i = line - 1; !el && i >= 1 && line - i <= {MAX_ANCHOR_SCAN_LINES}; i--) {{ \
             el = document.getElementById('wl-' + i + '-0'); \
           }} \
           if (!el) {{ \
             var marks = document.querySelectorAll('.wolf-src[data-col=\"0\"]'); \
             for (i = marks.length - 1; !el && i >= 0; i--) {{ \
               if (Number(marks[i].getAttribute('data-line')) <= line) {{ el = marks[i]; }} \
             }} \
           }} \
           if (!el) {{ return; }} \
           var vh = window.innerHeight, top = el.getBoundingClientRect().top; \
           var edge = Math.min(Math.max({MIN_EDGE_THRESHOLD_PX}, vh * {EDGE_THRESHOLD_FRACTION}), \
             vh * {MAX_EDGE_THRESHOLD_FRACTION}); \
           if (top >= edge && top <= vh - edge) {{ return; }} \
           window.scrollTo(0, window.scrollY + top - vh * {REST_POSITION_FRACTION}); \
         }})();"
    ))
}

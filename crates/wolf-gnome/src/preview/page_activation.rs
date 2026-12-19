//! The active range of the page of an edit pane that edits in place: which unit it hides behind a
//! slot, and the scripts that tell the page, through `ACTIVE_RANGE_SCRIPT`'s
//! `window.__wolfInPlace` (`specs/markdown-stylesheet.md#active-range`).
//!
//! The unit is the one that holds the pane's own cursor line in the unit table of the body the
//! page shows, which core's [`unit_at_line`] finds, and its slot is as tall as the unit's source
//! lines in editor cells (`specs/architecture.md#output-preview-core--front-end`).
//!
//! Data in, data out, so it runs in the fast unit suite. Whether WebKitGTK shows what the scripts
//! ask is the active-range smoke's question, which reads the log [`ACTIVE_RANGE_LOG_ENV`] turns
//! on.

use wolf_core::markdown::{unit_at_line, Unit};
use wolf_core::MarkdownCursor;

/// The environment variable that turns on the active-range log, a diagnostic: with it set, read
/// with `WOLF_FRAME_STATS`'s grammar, [`crate::frame_stats::is_enabled`], each script a pane sends
/// that changes its page's active range answers [`PAGE_READING_JS`], and the pane writes a
/// [`log_line`] of the answer to stderr.
pub const ACTIVE_RANGE_LOG_ENV: &str = "WOLF_ACTIVE_RANGE_LOG";

/// The start of every active-range log line, which [`log_line`] writes.
pub const ACTIVE_RANGE_LOG_PREFIX: &str = "wolf-active-range:";

/// An active range a page shows: the units that share a line with source lines `first` to
/// `last`, behind a slot `height` CSS pixels tall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Activation {
    /// The first source line, 1-based.
    pub first: u32,
    /// The last source line, 1-based and inclusive.
    pub last: u32,
    /// The slot's height, in CSS pixels.
    pub height: f64,
}

/// The activation an edit-in-place page owes `cursor`: the unit of `units`, the unit table of the
/// body the page shows, that holds the cursor's line, as [`unit_at_line`] finds it, so the last
/// unit for a line past the table's end, behind a slot of the unit's count of source lines times
/// `cell_h`, the height of one editor cell.
///
/// `None` for the cursor-unknown sentinel, a table with no unit, and a `cell_h` that is not a
/// finite number above 0.
#[must_use]
pub fn activation(units: &[Unit], cursor: MarkdownCursor, cell_h: f64) -> Option<Activation> {
    if !cell_h.is_finite() || cell_h <= 0.0 {
        return None;
    }
    let unit = unit_at_line(units, cursor.line)?;
    let lines = unit
        .last_line
        .checked_sub(unit.first_line)?
        .checked_add(1)?;
    Some(Activation {
        first: unit.first_line,
        last: unit.last_line,
        height: f64::from(lines) * cell_h,
    })
}

/// The script that makes `activation` the page's active range.
#[must_use]
pub fn activate_js(activation: Activation) -> String {
    let Activation {
        first,
        last,
        height,
    } = activation;
    format!("window.__wolfInPlace && window.__wolfInPlace.activate({first}, {last}, {height});")
}

/// The script that releases the page's active range.
pub const DEACTIVATE_JS: &str = "window.__wolfInPlace && window.__wolfInPlace.deactivate();";

/// An edit-in-place page's body swap: `swap`, the script that swaps a pushed body into the page,
/// between a read of the scroll position and `reapply` with it, then the activation of
/// `activation`, all in the swap's one JavaScript task.
///
/// The position is read before the swap because a body without its slot can leave the page too
/// short for it, and the engine clamps the scroll at its next read.
#[must_use]
pub fn swap_js(swap: &str, activation: Activation) -> String {
    let Activation {
        first,
        last,
        height,
    } = activation;
    format!(
        "(function () {{ var y = window.scrollY; {swap} var logic = window.__wolfInPlace; \
         if (!logic) {{ return; }} logic.reapply(y); logic.activate({first}, {last}, {height}); \
         }})();"
    )
}

/// The page reading the active-range log carries, a JSON string: `slot`, what `slot()` answers;
/// `hidden`, the `data-wolf-unit` of each element whose computed `display` is `none`; `scroll`,
/// how far the root's top sits above the viewport's; and `viewport`, `window.innerHeight`.
pub const PAGE_READING_JS: &str = "JSON.stringify({ \
     slot: window.__wolfInPlace ? window.__wolfInPlace.slot() : null, \
     hidden: Array.prototype.filter.call(document.querySelectorAll('[data-wolf-unit]'), \
       function (e) { return getComputedStyle(e).display === 'none'; }) \
       .map(function (e) { return e.getAttribute('data-wolf-unit'); }), \
     scroll: -document.documentElement.getBoundingClientRect().top, \
     viewport: window.innerHeight })";

/// `script`, then [`PAGE_READING_JS`], in one task, answering the reading.
#[must_use]
pub fn with_reading(script: &str) -> String {
    format!("(function () {{ {script} return {PAGE_READING_JS}; }})()")
}

/// One active-range log line, with no newline: [`ACTIVE_RANGE_LOG_PREFIX`], then
/// `win=<win> call=<call> page=<reading>`, where `call` is `load`, `move`, `swap` or
/// `deactivate` and `reading` is the page's answer to [`PAGE_READING_JS`].
#[must_use]
pub fn log_line(win: i64, call: &str, reading: &str) -> String {
    format!("{ACTIVE_RANGE_LOG_PREFIX} win={win} call={call} page={reading}")
}

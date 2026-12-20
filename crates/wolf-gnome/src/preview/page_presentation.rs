//! The page of an edit pane that edits in place: when it is presented its window's frame, whether
//! its pane counts as focused, the grid its pane takes from the page's answer, and the scripts
//! that tell the page, through `ACTIVE_RANGE_SCRIPT`'s `window.__wolfInPlace`
//! (`specs/markdown-stylesheet.md#active-range`).
//!
//! Data in, data out, so it runs in the fast unit suite. Whether WebKitGTK shows what the scripts
//! ask is the edit-in-place frame smokes' question, which reads the log [`ACTIVE_RANGE_LOG_ENV`]
//! turns on.

use crate::layout::PaneId;

/// The environment variable that turns on the active-range log, a diagnostic: with it set, read
/// with `WOLF_FRAME_STATS`'s grammar, [`crate::frame_stats::is_enabled`], each script a pane sends
/// that changes its page's active range answers [`PAGE_READING_JS`], and the pane writes a
/// [`log_line`] of the answer to stderr.
pub const ACTIVE_RANGE_LOG_ENV: &str = "WOLF_ACTIVE_RANGE_LOG";

/// The start of every active-range log line, which [`log_line`] writes.
pub const ACTIVE_RANGE_LOG_PREFIX: &str = "wolf-active-range:";

/// A grid size in cells, as the page answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    /// The columns.
    pub cols: u16,
    /// The rows.
    pub rows: u16,
}

/// The grid the page's answer `answer` names, the JSON `[columns, rows]` that [`PAGE_GRID_JS`]
/// posts: `None` unless it is an array of exactly two whole numbers from 1 to `u16::MAX`, as for
/// `null`, which a page that has not measured its cell answers.
#[must_use]
pub fn grid_size(answer: &str) -> Option<GridSize> {
    let value: serde_json::Value = serde_json::from_str(answer).ok()?;
    let [cols, rows] = value.as_array()?.as_slice() else {
        return None;
    };
    let count = |v: &serde_json::Value| u16::try_from(v.as_u64()?).ok().filter(|n| *n >= 1);
    Some(GridSize {
        cols: count(cols)?,
        rows: count(rows)?,
    })
}

/// The grid a pane sends Neovim for the page's answer `answer`, given `last_sent`, the size it
/// last sent: `None` for no answer or one equal to `last_sent`.
#[must_use]
pub fn resize(answer: Option<GridSize>, last_sent: Option<GridSize>) -> Option<GridSize> {
    answer.filter(|answer| Some(*answer) != last_sent)
}

/// What a page owes its window's frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing: the page holds the frame's body and its presentation.
    None,
    /// The presentation, over the body the page holds.
    Present,
    /// The body the frame names swapped in, then the presentation, in one JavaScript task.
    SwapAndPresent,
}

/// What a page owes a frame that names body version `named_version` and whose presentation is
/// `presentation`, when it shows body version `shown_version`, `None` for none swapped in since
/// its load, and was last presented `presented`.
///
/// [`Step::SwapAndPresent`] whenever the page shows another body, else [`Step::Present`] for a
/// presentation it was not last given, else [`Step::None`].
#[must_use]
pub fn step(
    shown_version: Option<u64>,
    presented: Option<&str>,
    named_version: u64,
    presentation: &str,
) -> Step {
    if shown_version != Some(named_version) {
        Step::SwapAndPresent
    } else if presented != Some(presentation) {
        Step::Present
    } else {
        Step::None
    }
}

/// Whether `pane` counts as focused for its presentation: it is `active`, the active pane, of a
/// tab that is `tab_focused`, the test GNOME's terminal cursor takes
/// (`specs/terminal-panes.md`).
#[must_use]
pub fn is_focused(tab_focused: bool, pane: PaneId, active: Option<PaneId>) -> bool {
    tab_focused && active == Some(pane)
}

/// The script that presents `presentation`, the JSON core's `markdown::presentation::build`
/// answers, over the body the page holds.
#[must_use]
pub fn present_js(presentation: &str) -> String {
    format!("window.__wolfInPlace && window.__wolfInPlace.present({presentation});")
}

/// The script that swaps a body in and presents `presentation` over it, in one JavaScript task:
/// a read of the scroll position, `swap`, the script that swaps the body in, then `present` with
/// the position it read.
///
/// The position is read before the swap because a body without its slot can leave the page too
/// short for it, and the engine clamps the scroll at its next read.
#[must_use]
pub fn swap_and_present_js(swap: &str, presentation: &str) -> String {
    format!(
        "(function () {{ var y = window.scrollY; {swap} var logic = window.__wolfInPlace; \
         if (!logic) {{ return; }} logic.present({presentation}, y); }})();"
    )
}

/// The body swap of a page whose window has no frame: as [`swap_and_present_js`], with
/// `reapply` in place of the present.
#[must_use]
pub fn swap_js(swap: &str) -> String {
    format!(
        "(function () {{ var y = window.scrollY; {swap} var logic = window.__wolfInPlace; \
         if (!logic) {{ return; }} logic.reapply(y); }})();"
    )
}

/// The script that releases the page's active range.
pub const DEACTIVATE_JS: &str = "window.__wolfInPlace && window.__wolfInPlace.deactivate();";

/// The script that asks the page to post its grid, through [`PAGE_GRID_JS`]'s report.
pub const ASK_GRID_JS: &str = "window.__wolfReportGrid && window.__wolfReportGrid();";

/// The name of the script message handler a page's view registers for [`PAGE_GRID_JS`]'s
/// reports.
pub const PAGE_GRID_HANDLER: &str = "wolfPageGrid";

/// The user script each page's view injects into its top frame at document start, after
/// `ACTIVE_RANGE_SCRIPT`: it defines `window.__wolfReportGrid`, which posts the JSON
/// `[columns, rows]` of `metrics()` to [`PAGE_GRID_HANDLER`], and calls it on every `resize`.
///
/// A `metrics()` of `null`, while the code face loads, is asked again once
/// `document.fonts.ready` settles, and posts nothing when it is still `null`.
pub const PAGE_GRID_JS: &str = "(function () {
  if (window.__wolfReportGrid) { return; }
  function report(retry) {
    var logic = window.__wolfInPlace;
    if (!logic || !document.body) { return; }
    var m = logic.metrics();
    if (m) {
      window.webkit.messageHandlers.wolfPageGrid.postMessage(JSON.stringify([m.columns, m.rows]));
    } else if (retry) {
      document.fonts.ready.then(function () { report(false); });
    }
  }
  window.__wolfReportGrid = function () { report(true); };
  window.addEventListener('resize', function () { report(true); });
})();";

/// The page reading the active-range log carries, a JSON string with these keys:
///
/// - `slot`, what `slot()` answers;
/// - `hidden`, the `data-wolf-unit` of each element whose computed `display` is `none`;
/// - `hiddenText`, for each unit with a hidden element, the `textContent` of its elements in
///   document order;
/// - `scroll`, how far the root's top sits above the viewport's;
/// - `viewport`, `window.innerHeight`;
/// - `cell`, what `metrics()` answers;
/// - `rows`, the `textContent` of each row drawn in the slot, in row order, with trailing white
///   space removed;
/// - `cursor`, the cursor drawn in the slot as `{width, border, background}`, its box's width,
///   its computed `borderTopStyle` and its computed `backgroundColor`, or `null`;
/// - `tops`, for each unit, the top in the document's coordinates of its first element that is
///   no run of source and lays out a box.
pub const PAGE_READING_JS: &str = "(function () {
  var logic = window.__wolfInPlace;
  var root = document.documentElement.getBoundingClientRect().top;
  var tagged = Array.prototype.slice.call(document.querySelectorAll('[data-wolf-unit]'));
  var unit = function (e) { return e.getAttribute('data-wolf-unit'); };
  var hidden = tagged.filter(function (e) { return getComputedStyle(e).display === 'none'; })
    .map(unit);
  var hiddenText = {};
  hidden.forEach(function (u) { hiddenText[u] = []; });
  tagged.forEach(function (e) {
    if (hiddenText.hasOwnProperty(unit(e))) { hiddenText[unit(e)].push(e.textContent); }
  });
  var tops = {};
  tagged.forEach(function (e) {
    var u = unit(e);
    if (tops.hasOwnProperty(u) || e.classList.contains('wolf-src')) { return; }
    if (e.getClientRects().length === 0) { return; }
    tops[u] = e.getBoundingClientRect().top - root;
  });
  var rows = Array.prototype.slice.call(document.querySelectorAll('.wolf-slot .wolf-row'))
    .sort(function (a, b) {
      return Number(a.getAttribute('data-row')) - Number(b.getAttribute('data-row'));
    })
    .map(function (r) { return r.textContent.replace(/\\s+$/, ''); });
  var box = document.querySelector('.wolf-slot .wolf-cursor');
  var cursor = null;
  if (box) {
    var style = getComputedStyle(box);
    cursor = {
      width: box.getBoundingClientRect().width,
      border: style.borderTopStyle,
      background: style.backgroundColor
    };
  }
  return JSON.stringify({
    slot: logic ? logic.slot() : null,
    hidden: hidden,
    hiddenText: hiddenText,
    scroll: -root,
    viewport: window.innerHeight,
    cell: logic ? logic.metrics() : null,
    rows: rows,
    cursor: cursor,
    tops: tops
  });
})()";

/// `script`, then [`PAGE_READING_JS`], in one task, answering the reading.
#[must_use]
pub fn with_reading(script: &str) -> String {
    format!("(function () {{ {script} return {PAGE_READING_JS}; }})()")
}

/// One active-range log line, with no newline: [`ACTIVE_RANGE_LOG_PREFIX`], then
/// `win=<win> call=<call> page=<reading>`, where `call` is `present`, `swap-present`, `swap` or
/// `deactivate` and `reading` is the page's answer to [`PAGE_READING_JS`].
#[must_use]
pub fn log_line(win: i64, call: &str, reading: &str) -> String {
    format!("{ACTIVE_RANGE_LOG_PREFIX} win={win} call={call} page={reading}")
}

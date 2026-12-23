//! The page of an edit pane that edits in place: when it is presented its window's frame, whether
//! its pane counts as focused, the grid its pane takes from the page's answer, the scripts that
//! tell the page, through `ACTIVE_RANGE_SCRIPT`'s `window.__wolfInPlace`
//! (`specs/edit-in-place-page.md#active-range`), where a menu anchored to a cell of the presented
//! grid opens and which of the page's answers for that cell it holds, which of the page's
//! answers for its view go to core (`specs/edit-in-place.md#the-slice`), and when the page is
//! handed core's match string (`specs/edit-in-place.md#search-matches`).
//!
//! Data in, data out, so it runs in the fast unit suite. Whether WebKitGTK shows what the scripts
//! ask, and where the menu opens over it, are the edit-in-place smokes' questions, which read the
//! log [`ACTIVE_RANGE_LOG_ENV`] turns on.

use crate::layout::PaneId;

/// The environment variable that turns on the active-range log, a diagnostic: with it set, read
/// with `WOLF_FRAME_STATS`'s grammar, [`crate::frame_stats::is_enabled`], each script a pane sends
/// that changes its page's active range answers [`PAGE_READING_JS`], and the pane writes a
/// [`log_line`] of the answer to stderr. Each placement of a completion popup anchored to a grid
/// cell writes a [`menu_log_line`] too, and the ask for that cell's box is [`cell_reading_js`].
/// Each view a pane forwards to core writes a [`view_log_line`].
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

/// The script that releases the page's active range and clears the ranges `paint()` painted.
pub const DEACTIVATE_JS: &str = "window.__wolfInPlace && window.__wolfInPlace.deactivate(); \
     window.__wolfInPlace && window.__wolfInPlace.paint('');";

/// What to hand a page's `paint()` when core answers `answer` for it, `None` for none, and it
/// was last handed `held`, `None` for none since its kind changed or it loaded: `answer` when it
/// is one and differs from `held`.
#[must_use]
pub fn paint_due<'a>(held: Option<&str>, answer: Option<&'a str>) -> Option<&'a str> {
    answer.filter(|answer| held != Some(*answer))
}

/// The script that hands `paint`, the string core's `markdown::projection::search_paint` answers,
/// to the page logic's `paint()` as a JavaScript string literal.
#[must_use]
pub fn paint_js(paint: &str) -> String {
    let literal = serde_json::Value::from(paint);
    format!("window.__wolfInPlace && window.__wolfInPlace.paint({literal});")
}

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
/// - `hidden`, the unit, `F-L`, of each tagged element whose computed `display` is `none`, a
///   tagged element being one whose `data-wolf-unit` names its unit with the key the body's
///   first node declares (specs/markdown-stylesheet.md#the-key);
/// - `hiddenText`, for each unit with a hidden element, the `textContent` of its elements in
///   document order;
/// - `scroll`, how far the root's top sits above the viewport's;
/// - `viewport`, `window.innerHeight`;
/// - `height`, `document.documentElement.scrollHeight`;
/// - `cell`, what `metrics()` answers;
/// - `rows`, the `textContent` of each row drawn in the slot, in row order, with trailing white
///   space removed;
/// - `cursor`, the cursor drawn in the slot as `{width, left, top, height, border, background}`,
///   its box's width, its client rect's left, top and height, its computed `borderTopStyle` and
///   its computed `backgroundColor`, or `null`;
/// - `tops`, for each unit, the top in the document's coordinates of its first element that is
///   no run of source and lays out a box.
pub const PAGE_READING_JS: &str = "(function () {
  var logic = window.__wolfInPlace;
  var root = document.documentElement.getBoundingClientRect().top;
  var first = document.body.firstChild;
  var key = first && first.nodeType === Node.ELEMENT_NODE ? first.getAttribute('data-wolf-key') : null;
  var named = /^(\\d+-\\d+) (\\S+)$/;
  var unit = function (e) {
    var m = named.exec(e.getAttribute('data-wolf-unit'));
    return m && m[2] === key ? m[1] : null;
  };
  var tagged = Array.prototype.slice.call(document.querySelectorAll('[data-wolf-unit]'))
    .filter(function (e) { return unit(e) !== null; });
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
    if (tops.hasOwnProperty(u) || e.tagName === 'SPAN') { return; }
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
    var rect = box.getBoundingClientRect();
    cursor = {
      width: rect.width,
      left: rect.left,
      top: rect.top,
      height: rect.height,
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
    height: document.documentElement.scrollHeight,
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

/// The start of every menu log line, which [`menu_log_line`] writes.
pub const MENU_LOG_PREFIX: &str = "wolf-menu:";

/// The start of the line a pane writes to stderr when an ask for the box of its menu's cell
/// fails, which it takes as an answer of none.
pub const MENU_ASK_FAILED_PREFIX: &str = "wolf-gnome: the menu's cell ask failed:";

/// The script that answers the box of the cell at row `row` and column `col` of the presented
/// grid, the JSON `cell()` answers, or `null` without the page logic.
#[must_use]
pub fn cell_js(row: i64, col: i64) -> String {
    format!(
        "(function () {{ var logic = window.__wolfInPlace; \
         return JSON.stringify(logic ? logic.cell({row}, {col}) : null); }})()"
    )
}

/// As [`cell_js`], for the active-range log: the JSON `{answer, reading}`, `answer` what
/// [`cell_js`] answers and `reading` [`PAGE_READING_JS`]'s object, read in the same task.
#[must_use]
pub fn cell_reading_js(row: i64, col: i64) -> String {
    format!(
        "(function () {{ var logic = window.__wolfInPlace; \
         return JSON.stringify({{answer: logic ? logic.cell({row}, {col}) : null, \
         reading: JSON.parse({PAGE_READING_JS})}}); }})()"
    )
}

/// The box of a cell of the presented grid, as the page's `cell()` answers it: CSS pixels in the
/// page's viewport, which are its view's logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellBox {
    /// The left edge.
    pub left: f64,
    /// The top edge.
    pub top: f64,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// The box the page's answer `answer` names, the JSON object [`cell_js`] answers: `None` unless
/// its `left`, `top`, `width` and `height` are finite numbers and the last two above 0, as for
/// `null`, which the page answers for a row it did not draw.
#[must_use]
pub fn cell_box(answer: &str) -> Option<CellBox> {
    let value: serde_json::Value = serde_json::from_str(answer).ok()?;
    let number = |key: &str| value.get(key)?.as_f64().filter(|n| n.is_finite());
    let cell = CellBox {
        left: number("left")?,
        top: number("top")?,
        width: number("width")?,
        height: number("height")?,
    };
    (cell.width > 0.0 && cell.height > 0.0).then_some(cell)
}

/// Where a menu anchored to `cell` puts its top-left corner in a view `view_height` tall: under
/// the cell at its left edge, or under a cell at the view's nearest edge when `cell` lies above
/// or below the view.
#[must_use]
pub fn menu_origin(cell: CellBox, view_height: f64) -> (f64, f64) {
    let top = cell.top.clamp(0.0, (view_height - cell.height).max(0.0));
    (cell.left, top + cell.height)
}

/// What a pane's completion menu holds of its page's answers: the cell it is anchored to, as a
/// window's grid row and column, the latest ask's token and the box answered to it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CellAnchor {
    cell: Option<(i64, i64, i64)>,
    asked: u64,
    held: Option<CellBox>,
}

impl CellAnchor {
    /// Anchors the menu to row `row` and column `col` of window `win`'s grid, answering the token
    /// of an ask to send when that cell differs from the one it was anchored to, whose box it
    /// drops.
    pub fn place(&mut self, win: i64, row: i64, col: i64) -> Option<u64> {
        if self.cell == Some((win, row, col)) {
            return None;
        }
        self.cell = Some((win, row, col));
        self.held = None;
        self.asked += 1;
        Some(self.asked)
    }

    /// The token of another ask for the menu's cell, after window `win`'s page was presented a
    /// frame or scrolled: `None` unless the menu is anchored to a cell of that window.
    pub fn again(&mut self, win: i64) -> Option<u64> {
        self.cell.filter(|cell| cell.0 == win)?;
        self.asked += 1;
        Some(self.asked)
    }

    /// Takes `answer` to the ask `token`, unless a later ask superseded it, and answers whether
    /// it took it.
    pub fn answered(&mut self, token: u64, answer: Option<CellBox>) -> bool {
        if token != self.asked {
            return false;
        }
        self.held = answer;
        true
    }

    /// The box the latest ask taken answered, `None` while none has been or it answered none.
    #[must_use]
    pub fn held(&self) -> Option<CellBox> {
        self.held
    }

    /// The cell the menu is anchored to, as `(win, row, col)`.
    #[must_use]
    pub fn cell(&self) -> Option<(i64, i64, i64)> {
        self.cell
    }

    /// Anchors the menu nowhere, keeping the token count, so an answer to an earlier ask stays
    /// superseded.
    pub fn clear(&mut self) {
        *self = Self {
            asked: self.asked,
            ..Self::default()
        };
    }
}

/// One menu log line, with no newline: [`MENU_LOG_PREFIX`], then `win=<win> row=<row> col=<col>
/// placed=<x>,<y> native=<x>,<y> view=<x>,<y>,<w>,<h> page=<page>`.
///
/// `cell` is the popup's anchor cell of window `win`'s grid, `placed` the popup's margins as set
/// and `native` where the grid's own cells put the anchor cell, in the pane view's container.
/// `view` is the bounds of the page's view in the same container and `page` the last answer to
/// [`cell_reading_js`] taken, running to the end of the line; a popup over a plain grid writes
/// `view=none page=none`.
#[must_use]
pub fn menu_log_line(
    win: i64,
    cell: (i64, i64),
    placed: (i32, i32),
    native: (f64, f64),
    view: Option<(f64, f64, f64, f64)>,
    page: Option<&str>,
) -> String {
    let view = view.map_or_else(
        || "none".to_owned(),
        |(x, y, w, h)| format!("{x},{y},{w},{h}"),
    );
    format!(
        "{MENU_LOG_PREFIX} win={win} row={} col={} placed={},{} native={},{} view={view} page={}",
        cell.0,
        cell.1,
        placed.0,
        placed.1,
        native.0,
        native.1,
        page.unwrap_or("none")
    )
}

/// The script that answers the page's view, the JSON string `view()` answers
/// (`specs/edit-in-place-page.md#the-view`), or `null` without the page logic and while it
/// answers none.
pub const VIEW_JS: &str =
    "(function () { var logic = window.__wolfInPlace; return logic ? logic.view() : null; })()";

/// The start of every view log line, which [`view_log_line`] writes.
pub const VIEW_LOG_PREFIX: &str = "wolf-page-view:";

/// One view log line, with no newline: [`VIEW_LOG_PREFIX`], then `win=<win> view=<view>`, where
/// `view` is the answer a pane forwarded to core, running to the end of the line.
#[must_use]
pub fn view_log_line(win: i64, view: &str) -> String {
    format!("{VIEW_LOG_PREFIX} win={win} view={view}")
}

/// What a pane holds of its asks for its edit-in-place page's view ([`VIEW_JS`]): whether an ask
/// is out, whether another was wanted since it went, and the answer last forwarded to core.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewAsks {
    asking: bool,
    stale: bool,
    forwarded: Option<String>,
}

impl ViewAsks {
    /// The page scrolled, was presented a frame or answered a grid that sends no resize: answers
    /// whether to send an ask now, which is when none is out.
    pub fn want(&mut self) -> bool {
        if self.asking {
            self.stale = true;
            return false;
        }
        self.asking = true;
        true
    }

    /// Takes `answer` to the ask that was out, a view or `None` for none: answers the view to
    /// forward, none for `None` or for the answer last forwarded, and whether to ask again, which
    /// is when another ask was wanted meanwhile, since the page may answer otherwise.
    pub fn answered(&mut self, answer: Option<&str>) -> (Option<String>, bool) {
        self.asking = false;
        let again = std::mem::take(&mut self.stale);
        let forward = answer
            .filter(|answer| self.forwarded.as_deref() != Some(*answer))
            .map(str::to_owned);
        if forward.is_some() {
            self.forwarded.clone_from(&forward);
        }
        (forward, again)
    }

    /// The answer last forwarded to core, `None` before the first.
    #[must_use]
    pub fn forwarded(&self) -> Option<&str> {
        self.forwarded.as_deref()
    }
}

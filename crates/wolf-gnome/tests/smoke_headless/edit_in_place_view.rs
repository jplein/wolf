//! The edit-in-place view smokes: an edit pane that edits in place hands its page's view to core,
//! so a scroll through an active range taller than the viewport shows the range's rows, scrolls
//! nothing in answer and settles, a unit that fits takes no slice, and the wheel scrolls the page
//! with no Neovim input; a relaunch restores such a pane with its cursor's unit raw and in view
//! (`specs/edit-in-place.md#the-slice`); Vim's scroll commands act against the page's viewport
//! (`specs/edit-in-place.md#vims-scroll-commands`); and a selection across a unit's end shows
//! both units raw with the selection drawn, and its end renders the unit left
//! (`specs/edit-in-place.md#the-refit`).
//!
//! The observables are the cage log's lines and readbacks the captive Neovim writes. With
//! `page_presentation::ACTIVE_RANGE_LOG_ENV` set, the app writes a reading of the page after each
//! script that changes its active range, as `edit_in_place_frames` reads it, and a
//! [`SL_VIEW_PREFIX`] line for each view a pane forwards to core. A smoke reads the page at other
//! moments, and scrolls it to a whole number of pixels, through the test-only `app.` action
//! [`SMOKE_PAGE_SCRIPT_ACTION`], which [`SMOKE_PAGE_SCRIPT_ENV`] arms: the scenario activates it
//! with `gdbus` over the cage's private session bus, naming a file that holds the script, and the
//! app writes the script's answer on a [`SL_SCRIPT_PREFIX`] line. Nothing is captured or OCRed.
//!
//! Each of scenario A's scripts answers one reading, as JSON, in the task that ran it: the slot's
//! top and height in the viewport, `metrics()`'s cell height, columns and rows, `innerHeight`,
//! `scrollY`, each drawn row's top in the viewport and its text with trailing white space
//! removed, and the drawn cursor's top and height; `null` while no slot stands or `metrics()`
//! answers none. A scrolling script also answers the scroll it set, its target. Scenario B reads
//! its restored page through a script of its own, [`SLB_SCRIPT`].
//!
//! ## Premises about the components
//!
//! - Under `cage`, WebKitGTK fires the page's `scroll` event after a `window.scrollTo`, so a
//!   script scrolls as a user does and dispatches no event of its own. Over a heading and a fenced
//!   block of 120 rows, on Linux, this printed `[500,1,2]`: the scroll position, the events before
//!   a dispatched one, and those after it, so a `scroll` dispatched on `document` reaches a
//!   listener on `window` as well:
//!
//!   ~~~sh
//!   p=$(mktemp -d /tmp/p.XXXXXX) && { printf "# Tall\n\n\`\`\`text\n";
//!     seq -f "row %03g of the tall block" 120; printf "\`\`\`\n"; } > "$p/scroll.md" &&
//!     nix develop --command tools/webview-probe.sh --markdown "$p/scroll.md" --js "let n = 0;
//!     addEventListener(\"scroll\", () => n++); scrollTo(0, 500); const y = scrollY;
//!     await new Promise((r) => setTimeout(r, 3000)); const before = n;
//!     document.dispatchEvent(new Event(\"scroll\", { bubbles: true })); return [y, before, n];"
//!   ~~~
//! - `runtime/nvim/init.lua` sets `linebreak`, so a row wraps only when its line is wider than the
//!   window: each reading's columns are checked against [`SL_LONGEST_LINE`] as a premise, so range
//!   row `r` of the block's unit is line `3 + r`.

use super::edit_in_place_frames::{
    assert_fr_units, fr_text, fr_units, near, write_fr_doc, FrLine, FrLog, FR_DOC_FILE, FR_HELPERS,
    FR_PAGE_SETTLE, FR_TOLERANCE_PX,
};
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::pointer::SCROLL_AXIS_VALUE;
use super::preview_appearance::preview_theme_pane_area;
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::page_presentation::ACTIVE_RANGE_LOG_ENV;

/// The Markdown buffer the smokes here edit in place. Its name carries no asserted term.
const SL_DOC_FILE: &str = "sldoc.md";

/// The start of the line the app writes for each view a pane forwards to core:
/// `page_presentation::VIEW_LOG_PREFIX`, re-typed so a rename of the crate's is retyped here.
const SL_VIEW_PREFIX: &str = "wolf-page-view:";

/// The start of the line the page-script action writes: `coordinator::SMOKE_PAGE_SCRIPT_PREFIX`,
/// re-typed for the same reason as [`SL_VIEW_PREFIX`].
pub(crate) const SL_SCRIPT_PREFIX: &str = "wolf-smoke-page-script: ";

/// The block's first line, its fence, and its first row, where scenario A puts the cursor.
const SL_BLOCK_FIRST: usize = 3;

/// The line of the block's first row, `row 001 of the tall block`.
const SL_BLOCK_ROW_LINE: usize = 4;

/// The block's unit's last line, the blank line after its closing fence.
const SL_BLOCK_LAST: usize = 125;

/// The rows of the block's unit, from its fence to its blank line, none wrapping.
const SL_BLOCK_ROWS: usize = SL_BLOCK_LAST - SL_BLOCK_FIRST + 1;

/// The block's unit as the readings name it.
const SL_BLOCK_UNIT: &str = "3-125";

/// The block's closing fence, where `k` from [`SL_BLOCK_LAST`] lands.
const SL_BLOCK_FENCE: usize = 124;

/// `After paragraph 01.`, the unit scenario A wheels over.
const SL_WHEEL_LINE: usize = 126;

/// `After paragraph 10.`, the unit that fits, which scenario A scrolls into. More than a viewport
/// of the document lies below it, so the page can scroll its first cell to the viewport's top.
const SL_FIT_LINE: usize = 144;

/// `After paragraph 38.`, the cursor scenario B saves and restores.
const SL_RESTORED_LINE: usize = 200;

/// The unit of [`SL_RESTORED_LINE`] as the readings name it.
const SL_RESTORED_UNIT: &str = "200-201";

/// The longest line of [`sl_lines`], in characters: a block row.
const SL_LONGEST_LINE: f64 = 25.0;

/// How many wheel detents scenario A sends over the page. A detent scrolls tens of px, as
/// `edit_in_place_page`'s wheel measures, and the premise on R10 checks that these cut the unit's
/// first row.
const SL_WHEEL_DETENTS: usize = 3;

/// The lines of [`SL_DOC_FILE`]: a heading, a blank line, a fenced `text` block of 120 rows, a
/// blank line, then 40 paragraphs, each followed by a blank line.
fn sl_lines() -> Vec<String> {
    let mut lines = vec![
        "# Tall block".to_owned(),
        String::new(),
        "```text".to_owned(),
    ];
    lines.extend((1..=120).map(|k| format!("row {k:03} of the tall block")));
    lines.extend(["```".to_owned(), String::new()]);
    for k in 1..=40 {
        lines.extend([format!("After paragraph {k:02}."), String::new()]);
    }
    lines
}

/// The text of [`SL_DOC_FILE`]: [`sl_lines`], each ended by a newline.
fn sl_body() -> String {
    sl_lines().iter().map(|line| format!("{line}\n")).collect()
}

/// The text of 1-based line `line` of [`sl_lines`].
fn sl_line(line: usize) -> String {
    sl_lines()[line - 1].clone()
}

/// [`sl_body`]'s units, written out by hand: `1-2`, the block's `3-125`, and paragraph k's
/// `(124+2k)-(125+2k)` for k from 1 to 40.
fn sl_units() -> Vec<(u32, u32)> {
    let mut units = vec![(1, 2), (3, 125)];
    units.extend((1..=40).map(|k| (124 + 2 * k, 125 + 2 * k)));
    units
}

/// Panics as a premise of `smoke` unless [`sl_body`]'s unit table is [`sl_units`], which the
/// assertions name, and the lines they name hold the text they say.
fn assert_sl_units(smoke: &str) {
    let table: Vec<(u32, u32)> = unit_table(&sl_body())
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table,
        sl_units(),
        "{smoke}: premise: {SL_DOC_FILE}'s unit table must be the units the assertions name"
    );
    let named = [
        (SL_BLOCK_ROW_LINE, "row 001 of the tall block"),
        (SL_BLOCK_FENCE, "```"),
        (SL_WHEEL_LINE, "After paragraph 01."),
        (SL_FIT_LINE, "After paragraph 10."),
        (SL_RESTORED_LINE, "After paragraph 38."),
    ];
    for (line, text) in named {
        assert_eq!(
            sl_line(line),
            text,
            "{smoke}: premise: line {line} of {SL_DOC_FILE} must be the line its constant names"
        );
    }
    let longest = sl_lines().iter().map(|line| line.chars().count()).max();
    assert_eq!(
        longest.map(|n| n as f64),
        Some(SL_LONGEST_LINE),
        "{smoke}: premise: SL_LONGEST_LINE must be the length of {SL_DOC_FILE}'s longest line"
    );
}

/// Writes [`sl_body`] into `cwd` as [`SL_DOC_FILE`].
fn write_sl_doc(smoke: &str, cwd: &Path) {
    let body = sl_body();
    // The writer ends the file in a newline of its own, so the body gives it one fewer.
    let body = body.strip_suffix('\n').unwrap_or(&body);
    write_relaunch_fixtures(smoke, cwd, &[(SL_DOC_FILE, body)]);
}

/// The page script every reading runs, before `@LABEL@` and `@SCROLL@` are filled in: `@SCROLL@`
/// may set `target` and scroll to it, and the script answers the reading the module's doc
/// describes as one JSON string.
const SL_SCRIPT_TEMPLATE: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var target = null;
  @SCROLL@
  var slot = document.querySelector('.wolf-slot');
  var m = logic ? logic.metrics() : null;
  var reading = null;
  if (slot && m) {
    var box = slot.getBoundingClientRect();
    var rows = Array.prototype.map.call(slot.querySelectorAll('.wolf-row'), function (e) {
      return { top: e.getBoundingClientRect().top, text: e.textContent.replace(/\s+$/, '') };
    });
    var c = slot.querySelector('.wolf-cursor');
    var cursor = c ? c.getBoundingClientRect() : null;
    reading = {
      slotTop: box.top,
      slotHeight: box.height,
      cell: m.height,
      columns: m.columns,
      gridRows: m.rows,
      viewport: window.innerHeight,
      scrollY: window.scrollY,
      rows: rows,
      cursor: cursor ? { top: cursor.top, height: cursor.height } : null
    };
  }
  return JSON.stringify({ label: '@LABEL@', target: target, reading: reading });
})()"#;

/// What a reading's script does before it reads, with `s` the page logic's `slot()`.
#[derive(Clone, Copy)]
enum SlScroll {
    /// Nothing.
    Read,
    /// Puts the slot's middle in the viewport's middle.
    Middle,
    /// Puts the slot's bottom 50 px above the viewport.
    Past,
    /// Puts the viewport's top at the middle of the slot's first cell.
    Fit,
}

impl SlScroll {
    /// The scroll target, in the script's terms.
    fn target(self) -> Option<&'static str> {
        match self {
            Self::Read => None,
            Self::Middle => Some("Math.round(s.top + s.height / 2 - innerHeight / 2)"),
            Self::Past => Some("Math.ceil(s.top + s.height) + 50"),
            Self::Fit => Some("Math.ceil(s.top + logic.metrics().height / 2)"),
        }
    }
}

/// The page script for the reading `label`, after `scroll`.
fn sl_script(label: &str, scroll: SlScroll) -> String {
    let scroll = scroll.target().map_or_else(String::new, |target| {
        format!(
            "var s = logic ? logic.slot() : null;\n  if (s) {{ target = {target}; \
             window.scrollTo(0, target); }}"
        )
    });
    SL_SCRIPT_TEMPLATE
        .replace("@SCROLL@", &scroll)
        .replace("@LABEL@", label)
}

/// One reading a page script answered, as the module's doc describes it.
#[derive(Debug)]
struct SlReading {
    /// The slot's top in the viewport.
    slot_top: f64,
    /// The slot's height.
    slot_height: f64,
    /// `metrics()`'s cell height.
    cell: f64,
    /// `metrics()`'s columns.
    columns: f64,
    /// `metrics()`'s rows.
    grid_rows: f64,
    /// `innerHeight`.
    viewport: f64,
    /// `scrollY`.
    scroll_y: f64,
    /// Each drawn row's top in the viewport and its trimmed text.
    rows: Vec<(f64, String)>,
    /// The drawn cursor's top in the viewport and its height, `None` with no cursor.
    cursor: Option<(f64, f64)>,
}

impl SlReading {
    /// Parses a script's `reading`, `None` for `null` or anything else that is no reading.
    fn parse(value: &Value) -> Option<Self> {
        let number = |key: &str| value[key].as_f64();
        let rows = value["rows"]
            .as_array()?
            .iter()
            .map(|row| Some((row["top"].as_f64()?, row["text"].as_str()?.to_owned())))
            .collect::<Option<Vec<_>>>()?;
        let cursor = &value["cursor"];
        let cursor = if cursor.is_null() {
            None
        } else {
            Some((cursor["top"].as_f64()?, cursor["height"].as_f64()?))
        };
        Some(Self {
            slot_top: number("slotTop")?,
            slot_height: number("slotHeight")?,
            cell: number("cell")?,
            columns: number("columns")?,
            grid_rows: number("gridRows")?,
            viewport: number("viewport")?,
            scroll_y: number("scrollY")?,
            rows,
            cursor,
        })
    }

    /// Whether the drawn cursor lies wholly inside the viewport, within [`FR_TOLERANCE_PX`].
    fn cursor_in_view(&self) -> bool {
        self.cursor.is_some_and(|(top, height)| {
            top >= -FR_TOLERANCE_PX && top + height <= self.viewport + FR_TOLERANCE_PX
        })
    }

    /// Each range row of the block's unit whose box, the slot's top plus `r` cells, meets the
    /// viewport and has no drawn row at that top holding line `3 + r`, described with what is
    /// drawn there; and how many rows meet the viewport.
    fn missing_block_rows(&self) -> (Vec<String>, usize) {
        let mut missing = Vec::new();
        let mut met = 0;
        for r in 0..SL_BLOCK_ROWS {
            let top = self.slot_top + r as f64 * self.cell;
            if top >= self.viewport - FR_TOLERANCE_PX || top + self.cell <= FR_TOLERANCE_PX {
                continue;
            }
            met += 1;
            let line = SL_BLOCK_FIRST + r;
            let want = sl_line(line);
            let at: Vec<&str> = self
                .rows
                .iter()
                .filter(|(row_top, _)| near(*row_top, top))
                .map(|(_, text)| text.as_str())
                .collect();
            if !at.contains(&want.as_str()) {
                missing.push(format!(
                    "row {r}, line {line}, at {top}: {at:?} not {want:?}"
                ));
            }
        }
        (missing, met)
    }
}

/// One answer of the page-script action, by the label its script answered.
#[derive(Debug)]
pub(crate) struct SlAnswer {
    /// The script's label.
    label: String,
    /// The window whose page ran it.
    pub(crate) win: i64,
    /// The scroll the script set, `None` for a reading script or a page with no slot.
    target: Option<f64>,
    /// The reading, `None` for `null`.
    reading: Option<SlReading>,
    /// The answer as the log holds it, for the readings lines.
    pub(crate) raw: String,
}

/// Parses a cage-log line that starts with [`SL_SCRIPT_PREFIX`]: `win=<win> answer=<JSON>`.
fn parse_sl_answer(line: &str) -> Result<SlAnswer, String> {
    let body = line
        .strip_prefix(SL_SCRIPT_PREFIX)
        .ok_or_else(|| format!("it does not start with {SL_SCRIPT_PREFIX:?}"))?;
    let (head, raw) = body.split_once(" answer=").ok_or_else(|| {
        "it has no ` answer=` field: the script failed or found no page".to_owned()
    })?;
    let win = head
        .strip_prefix("win=")
        .ok_or_else(|| format!("{head:?} has no `win=` field"))?
        .parse()
        .map_err(|e| format!("its `win=` is no window handle: {e}"))?;
    let value: Value = serde_json::from_str(raw).map_err(|e| format!("its answer: {e}"))?;
    let label = value["label"]
        .as_str()
        .ok_or_else(|| "its answer has no label".to_owned())?
        .to_owned();
    Ok(SlAnswer {
        label,
        win,
        target: value["target"].as_f64(),
        reading: SlReading::parse(&value["reading"]),
        raw: raw.to_owned(),
    })
}

/// A smoke's cage log: its active-range lines, split at its markers, and the views forwarded and
/// the page-script answers it holds.
pub(crate) struct SlLog {
    /// The active-range lines, which also checks the markers.
    pub(crate) fr: FrLog,
    /// Each forwarded view's window, how many markers come before its line, and the body version
    /// its `frame` names, `None` when it names none.
    views: Vec<(i64, usize, Option<u64>)>,
    /// Every page-script answer, in order.
    answers: Vec<SlAnswer>,
}

impl SlLog {
    /// Reads `smoke`'s cage log in `runtime_dir`. Panics as a precondition as [`FrLog::read`]
    /// does, and unless every page-script line and view line parses.
    pub(crate) fn read(smoke: &str, runtime_dir: &Path, markers: &[&str]) -> Self {
        let fr = FrLog::read(smoke, runtime_dir, markers);
        let log = std::fs::read_to_string(&fr.path).unwrap_or_else(|e| {
            panic!(
                "{smoke}: could not read the cage log {}: {e}",
                fr.path.display()
            )
        });
        let mut views = Vec::new();
        let mut answers = Vec::new();
        let mut seen = 0;
        for line in log.lines() {
            if markers.contains(&line) {
                seen += 1;
            } else if let Some(body) = line.strip_prefix(SL_VIEW_PREFIX) {
                let win = body
                    .split_whitespace()
                    .find_map(|field| field.strip_prefix("win="))
                    .and_then(|win| win.parse().ok())
                    .unwrap_or_else(|| {
                        panic!("{smoke}: the view line {line:?} names no window as `win=<n>`")
                    });
                let version = body
                    .split_once(" view=")
                    .and_then(|(_, view)| serde_json::from_str::<Value>(view).ok())
                    .and_then(|view| view["frame"]["version"].as_u64());
                views.push((win, seen, version));
            } else if line.starts_with(SL_SCRIPT_PREFIX) {
                answers.push(parse_sl_answer(line).unwrap_or_else(|why| {
                    panic!("{smoke}: the page-script line {line:?} does not parse: {why}")
                }));
            }
        }
        Self { fr, views, answers }
    }

    /// The answer labelled `label`. Panics as a precondition unless there is exactly one.
    pub(crate) fn answer(&self, smoke: &str, label: &str) -> &SlAnswer {
        let found: Vec<&SlAnswer> = self.answers.iter().filter(|a| a.label == label).collect();
        assert_eq!(
            found.len(),
            1,
            "{smoke}: precondition: the cage log must hold one page-script answer labelled \
             {label}; it holds {}. The scenario runs each script once and waits for its line",
            found.len()
        );
        found[0]
    }

    /// How many views of window `win` were forwarded after marker `after`, or the log's start
    /// for `0`, and before marker `before`.
    fn views_between(&self, win: i64, after: usize, before: usize) -> usize {
        self.views
            .iter()
            .filter(|&&(w, seen, _)| w == win && seen >= after && seen < before)
            .count()
    }

    /// The body version each view of window `win` names, in order, with how many markers come
    /// before its line.
    pub(crate) fn view_versions(&self, win: i64) -> Vec<(usize, Option<u64>)> {
        self.views
            .iter()
            .filter(|&&(w, _, _)| w == win)
            .map(|&(_, seen, version)| (seen, version))
            .collect()
    }

    /// Prints the active-range lines, the views and the answers on `<smoke> readings:` lines.
    pub(crate) fn print(&self, smoke: &str) {
        self.fr.print(smoke);
        for (win, seen, version) in &self.views {
            eprintln!(
                "{smoke} readings: a view of window {win} after marker {seen}, naming body \
                 version {version:?}"
            );
        }
        for answer in &self.answers {
            eprintln!(
                "{smoke} readings: {} of window {}: {}",
                answer.label, answer.win, answer.raw
            );
        }
    }
}

/// A reading's summary for a failure message: its numbers, rows and cursor, or `none`.
fn sl_text(answer: &SlAnswer) -> String {
    answer.reading.as_ref().map_or_else(
        || format!("{} answered no reading", answer.label),
        |r| {
            format!(
                "{} {{slot top {}, slot height {}, cell {}, columns {}, rows {}, viewport {}, \
                 scrollY {}, {} rows drawn, cursor {:?}}}",
                answer.label,
                r.slot_top,
                r.slot_height,
                r.cell,
                r.columns,
                r.grid_rows,
                r.viewport,
                r.scroll_y,
                r.rows.len(),
                r.cursor
            )
        },
    )
}

// --- A: a scroll through a tall block ----------------------------------------------------------

/// The readings [`SLA_BODY`] has the page answer, in order, with what each script does first.
const SLA_READINGS: [(&str, SlScroll); 10] = [
    ("R1", SlScroll::Read),
    ("R2", SlScroll::Middle),
    ("R3", SlScroll::Read),
    ("R4", SlScroll::Read),
    ("R5", SlScroll::Past),
    ("R6", SlScroll::Read),
    ("R7", SlScroll::Read),
    ("R8", SlScroll::Fit),
    ("R9", SlScroll::Read),
    ("R10", SlScroll::Read),
];

/// The markers [`SLA_BODY`] writes to stderr, in order; each splits the cage log.
const SLA_MARKERS: [&str; 11] = [
    "SLA_M1_ARRIVED",
    "SLA_M2_MIDDLE",
    "SLA_M3_IDLE",
    "SLA_M4_PAST",
    "SLA_M5_K",
    "SLA_M6_BEFORE_FIT",
    "SLA_M7_FIT",
    "SLA_M8_BEFORE_WHEEL",
    "SLA_M9_WHEELED",
    "SLA_M10_BEFORE_J",
    "SLA_M11_HELD_J",
];

/// How many `j`s beyond R1's grid rows [`SLA_BODY`] types down the block, so the cursor reaches the
/// window's last row and moves on past it.
const SLA_HOLD_EXTRA: usize = 10;

/// What each of [`SLA_BODY`]'s exit codes means, for failure messages.
const SLA_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it. 17: Neovim did not answer readback C1, after the scroll past the block. 18: C2, after \
     `k`. 19: F0, before the scroll into the unit that fits. 20: F1, after it. 30: W0, before the \
     wheel. 31: W1, after it.";

/// Shell helpers [`SLA_BODY`] uses, after [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and
/// [`FR_HELPERS`].
///
/// `page_script <file>` activates [`SMOKE_PAGE_SCRIPT_ACTION`] with `<file>` over the app's bus,
/// exits 16 unless `gdbus` exits 0 and the cage log gains one more [`SL_SCRIPT_PREFIX`] line
/// within `FILE_TRIES` polls, then settles.
pub(crate) const SL_HELPERS: &str = r#"
# A view's way to core, a slice's frame and its present; and a stretch with nothing sent.
EXCHANGE_SETTLE=2.0
IDLE_SETTLE=2.0

page_script_lines() {
    grep -cF -- "$SL_PREFIX" "$SL_LOG" || true
}

page_script() {
    _ps_before=$(page_script_lines)
    _ps_rc=0
    gdbus call --session --dest "$SL_APP_ID" --object-path "$SL_APP_PATH" \
        --method org.gtk.Actions.Activate "$SL_ACTION" "[<'$1'>]" "{}" >/dev/null || _ps_rc=$?
    if [ "$_ps_rc" -ne 0 ]; then
        echo "wolf-gnome page-view smoke: gdbus Activate $SL_ACTION $1 exited $_ps_rc, not 0." >&2
        exit 16
    fi
    _ps_n=0
    while [ "$(page_script_lines)" -le "$_ps_before" ]; do
        _ps_n=$((_ps_n + 1))
        if [ "$_ps_n" -ge "$FILE_TRIES" ]; then
            echo "wolf-gnome page-view smoke: the app logged no answer to $1." >&2
            exit 16
        fi
        sleep "$WAIT_INTERVAL"
    done
    sleep "$SETTLE"
}
"#;

/// Body of [`a_scroll_through_a_tall_block_shows_its_rows_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`SL_DOC_FILE`] on [`SL_BLOCK_ROW_LINE`] and toggle it in place; R1, M1. R2, which
/// scrolls the slot's middle to the viewport's, R3, M2; an idle settle, R4, M3. R5, which scrolls
/// past the slot, R6, M4, read C1. Type `k`, R7, M5, read C2. Move to [`SL_FIT_LINE`], read F0,
/// M6; R8, which scrolls into the unit's first cell, M7, read F1. Move to [`SL_WHEEL_LINE`], read
/// W0, R9, M8; wheel [`SL_WHEEL_DETENTS`] detents down over the page's middle, R10, M9, read W1.
/// Move to [`SL_BLOCK_ROW_LINE`], M10; type as many `j`s as R1's grid rows and
/// [`SLA_HOLD_EXTRA`] more, 30 ms apart, then settle, M11.
/// Each reading and marker follows a settle, and no readback stands where the window must
/// present a cursor, since a typed command line presents it with none.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | a page script did not run |
/// | `17` to `20` | Neovim did not answer readback C1, C2, F0 or F1 |
/// | `30`, `31` | Neovim did not answer readback W0 or W1 |
const SLA_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome page-view smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $SL_DOC"
nvim_ex "call cursor($SL_BLOCK_ROW, 1)"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
page_script "$SL_R1"
echo "$SL_M1" >&2

# --- The block's middle, then a stretch with no key ----------------------------
page_script "$SL_R2"
sleep "$EXCHANGE_SETTLE"
page_script "$SL_R3"
echo "$SL_M2" >&2
sleep "$IDLE_SETTLE"
page_script "$SL_R4"
echo "$SL_M3" >&2

# --- Past the block's end, then k ----------------------------------------------
page_script "$SL_R5"
sleep "$EXCHANGE_SETTLE"
page_script "$SL_R6"
echo "$SL_M4" >&2
read_back "$SL_C1" "[line('.')]" 17
wtype -- k
sleep "$MOVE_SETTLE"
page_script "$SL_R7"
echo "$SL_M5" >&2
read_back "$SL_C2" "[line('.')]" 18

# --- A unit that fits ----------------------------------------------------------
nvim_ex "call cursor($SL_FIT, 1)"
sleep "$MOVE_SETTLE"
read_back "$SL_F0" "[line('.'), line('w0')]" 19
echo "$SL_M6" >&2
page_script "$SL_R8"
sleep "$EXCHANGE_SETTLE"
echo "$SL_M7" >&2
read_back "$SL_F1" "[line('.'), line('w0')]" 20

# --- The wheel over the page ---------------------------------------------------
nvim_ex "call cursor($SL_WHEEL, 1)"
sleep "$MOVE_SETTLE"
read_back "$SL_W0" "[line('.'), line('w0')]" 30
page_script "$SL_R9"
echo "$SL_M8" >&2
hsend motion "$SL_PAGE_X" "$SL_PAGE_Y"
sleep "$SETTLE"
n=0
while [ "$n" -lt "$SL_DETENTS" ]; do
    hstep axis "$SL_AXIS" 1
    n=$((n + 1))
done
hsend motion 1 1
sleep "$EXCHANGE_SETTLE"
page_script "$SL_R10"
echo "$SL_M9" >&2
read_back "$SL_W1" "[line('.'), line('w0')]" 31

# --- Holding j down the block --------------------------------------------------
nvim_ex "call cursor($SL_BLOCK_ROW, 1)"
sleep "$MOVE_SETTLE"
echo "$SL_M10" >&2
hold=$(grep -F -- "$SL_PREFIX" "$SL_LOG" | grep -F '"label":"R1"' \
    | sed -n 's/.*"gridRows":\([0-9][0-9]*\).*/\1/p' | head -n 1)
keys=""
n=0
while [ "$n" -lt $((${hold:-0} + SL_HOLD_EXTRA)) ]; do
    keys="${keys}j"
    n=$((n + 1))
done
wtype -d 30 -- "$keys"
sleep "$EXCHANGE_SETTLE"
echo "$SL_M11" >&2

hsend quit
exit 0
"#;

/// **An edit-in-place page scrolled through a code block taller than its viewport shows the
/// block's rows wherever it stops, scrolls nothing in answer, keeps the slot's height past the
/// block's end and follows `k` back; a unit that fits takes no slice; the exchange settles; the
/// wheel scrolls the page and moves no cursor; and holding `j` down the block draws the cursor's
/// row at every present.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`SLA_BODY`] walks [`SL_DOC_FILE`] through its steps, the page
/// answering [`SLA_READINGS`] in turn and [`SLA_MARKERS`] splitting the cage log. The window is
/// the one R1's answer names. "A view between `Ma` and `Mb`" is a [`SL_VIEW_PREFIX`] line of the
/// window's between those markers. C1 and C2 read `[line('.')]`, F0, F1, W0 and W1
/// `[line('.'), line('w0')]`. `set1` and `set2` are R2's and R5's `scrollY`.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`sl_body`]'s unit table is [`sl_units`]; the scenario ran; every readback exists; each marker is one whole line of the cage log, in order; every active-range, view and page-script line parses; each reading has one answer, all from one window | precondition |
/// | — | R1 has a reading with at least [`SL_LONGEST_LINE`] columns, fewer rows than the block's unit and a slot at least three viewports tall; the window's last active-range line before M1 hides exactly `3-125`; R2's, R5's and R8's `scrollY` are their targets; R5's slot lies wholly above the viewport; C2 is [`SL_BLOCK_FENCE`]; F0's line is [`SL_FIT_LINE`] and R8's slot's top lies within one cell above the viewport's; W0's line is [`SL_WHEEL_LINE`], R10's `scrollY` is above R9's and its slot's top above the viewport | premise |
/// | SL1 | in R3, each range row `r` of the block whose box, the slot's top plus `r` cells, meets the viewport has a drawn row at that top, within [`FR_TOLERANCE_PX`], holding line `3 + r`, and some row meets it | discriminator |
/// | SL2 | R3's drawn cursor lies wholly inside the viewport, and R3's and R4's `scrollY` are `set1` | discriminator |
/// | SL3 | R6's slot is as tall as the block's unit's rows, R6's `scrollY` is `set2`, and C1 is [`SL_BLOCK_LAST`] | discriminator |
/// | SL4 | R7's drawn cursor lies wholly inside the viewport, and R7's `scrollY` is below `set2` | discriminator |
/// | — | at least one view between M6 and M7 | premise |
/// | SL5 | no `present`, `swap-present` or `patch-present` line of the window between M6 and M7, and F1 is F0 | discriminator |
/// | SL6 | exactly one view between M1 and M3 | discriminator |
/// | SL7 | at least one view between M8 and M9, and W1 is W0 | discriminator |
/// | — | between M10 and M11, at least as many active-range lines of the window that hold a slot and hide exactly `3-125` as R1 has grid rows | premise |
/// | SL9 | each of those lines draws a cursor and no empty row, every block row from line 3 to well past the window's last holding text | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - The page can scroll its slot wholly above the viewport and the unit that fits through it:
///   R5's and R8's premise rows check it on every run.
/// - A readback's command line presents the window with no cursor, so none stands between M1 and
///   M3, between M6 and M7, or between M8 and M9.
/// - The `j`s outnumber the window's rows, so from the block's first row they take the cursor
///   past the window's last row while rows of the block lie below it; SL9's premise row counts
///   the presents they bring.
#[test]
fn a_scroll_through_a_tall_block_shows_its_rows_under_cage() {
    const SMOKE: &str = "a_scroll_through_a_tall_block_shows_its_rows_under_cage";

    assert_sl_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_sl_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_sl_a_unused.png");
    let read = |name: &str| runtime_dir.join(format!("wolf_gnome_sl_a_{name}.txt"));
    let [c1_path, c2_path, f0_path, f1_path, w0_path, w1_path] =
        ["c1", "c2", "f0", "f1", "w0", "w1"].map(read);
    let readbacks = [&c1_path, &c2_path, &f0_path, &f1_path, &w0_path, &w1_path];
    for path in readbacks {
        clear_evidence(path, SMOKE);
    }
    let scripts: Vec<(&str, PathBuf)> = SLA_READINGS
        .iter()
        .map(|&(label, scroll)| {
            let path = runtime_dir.join(format!("wolf_gnome_sl_a_{label}.js"));
            std::fs::write(&path, sl_script(label, scroll)).unwrap_or_else(|e| {
                panic!(
                    "{SMOKE}: failed to write the script {}: {e}",
                    path.display()
                )
            });
            (label, path)
        })
        .collect();

    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    let page_x = pixel_target(area_x + area_w / 2.0, "the page's middle column");
    let page_y = pixel_target(area_y + area_h / 2.0, "the page's middle row");

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{SLA_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("SL_DOC", SL_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("SL_BLOCK_ROW", SL_BLOCK_ROW_LINE.to_string())
        .env("SL_FIT", SL_FIT_LINE.to_string())
        .env("SL_WHEEL", SL_WHEEL_LINE.to_string())
        .env("SL_PAGE_X", page_x.to_string())
        .env("SL_PAGE_Y", page_y.to_string())
        .env("SL_DETENTS", SL_WHEEL_DETENTS.to_string())
        .env("SL_HOLD_EXTRA", SLA_HOLD_EXTRA.to_string())
        .env("SL_AXIS", SCROLL_AXIS_VALUE)
        .env("SL_C1", &c1_path)
        .env("SL_C2", &c2_path)
        .env("SL_F0", &f0_path)
        .env("SL_F1", &f1_path)
        .env("SL_W0", &w0_path)
        .env("SL_W1", &w1_path);
    for (label, path) in &scripts {
        cmd.env(format!("SL_{label}"), path);
    }
    for (n, marker) in SLA_MARKERS.iter().enumerate() {
        cmd.env(format!("SL_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place view scenario");
    let code = status.code();
    if !code.is_some_and(|code| SLA_EXITS.contains(&code) || SLA_LATE_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &readbacks,
        codes: SLA_CODES,
    };
    evidence.require(&readbacks, "C1 to W1");
    let [c1, c2] = [&c1_path, &c2_path].map(|path| read_ints(path, 1, SMOKE)[0]);
    let [f0, f1, w0, w1] = [&f0_path, &f1_path, &w0_path, &w1_path].map(|p| read_ints(p, 2, SMOKE));
    let log = SlLog::read(SMOKE, &runtime_dir, &SLA_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: C1 {c1}, C2 {c2}, F0 {f0:?}, F1 {f1:?}, W0 {w0:?}, W1 {w1:?}");
    let r = |label: &str| log.answer(SMOKE, label);
    let win = r("R1").win;
    let others: Vec<(&str, i64)> = log
        .answers
        .iter()
        .filter(|a| a.win != win)
        .map(|a| (a.label.as_str(), a.win))
        .collect();
    assert!(
        others.is_empty(),
        "{SMOKE}: precondition: every page script must run in window {win}'s page, R1's, in a \
         lone pane; these ran elsewhere: {others:?}"
    );
    let reading = |label: &str| r(label).reading.as_ref();

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    let arrived = log.fr.last_before(win, 1);
    pt_check(
        &mut failures,
        "SL1",
        reading("R1").is_some_and(|r1| {
            r1.columns >= SL_LONGEST_LINE
                && r1.grid_rows < SL_BLOCK_ROWS as f64
                && r1.slot_height >= 3.0 * r1.viewport
        }) && arrived.and_then(FrLine::hidden) == Some(vec![SL_BLOCK_UNIT]),
        || {
            format!(
                "premise: on the block's first row, R1 must have at least {SL_LONGEST_LINE} \
                 columns, so no row wraps, fewer rows than the unit's {SL_BLOCK_ROWS}, so the \
                 window shows a slice, and a slot at least three viewports tall, and the window's \
                 last active-range line before M1 must hide exactly {SL_BLOCK_UNIT}. R1 is {}; \
                 that line is {}",
                sl_text(r("R1")),
                arrived.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );
    let scrolled_to = |label: &str| {
        let answer = r(label);
        answer
            .target
            .zip(answer.reading.as_ref())
            .is_some_and(|(target, reading)| near(reading.scroll_y, target))
    };
    for (id, label) in [("SL2", "R2"), ("SL3", "R5")] {
        pt_check(&mut failures, id, scrolled_to(label), || {
            format!(
                "premise: {label}'s scrollY must be the target its script scrolled to, {:?}; it \
                 is {}",
                r(label).target,
                sl_text(r(label))
            )
        });
    }
    let set1 = reading("R2").map(|r2| r2.scroll_y);
    let set2 = reading("R5").map(|r5| r5.scroll_y);

    let (missing, met) = reading("R3").map_or_else(
        || (vec!["(no reading)".to_owned()], 0),
        SlReading::missing_block_rows,
    );
    pt_check(&mut failures, "SL1", missing.is_empty() && met > 0, || {
        format!(
            "scrolled to the block's middle, every range row whose box meets the viewport must \
             have a drawn row at its top holding its line once the exchange settled; {met} rows \
             meet it and these do not hold their line: {missing:?}. R3 is {}",
            sl_text(r("R3"))
        )
    });
    let held = |label: &str, set: Option<f64>| {
        reading(label)
            .zip(set)
            .is_some_and(|(reading, set)| near(reading.scroll_y, set))
    };
    pt_check(
        &mut failures,
        "SL2",
        reading("R3").is_some_and(SlReading::cursor_in_view)
            && held("R3", set1)
            && held("R4", set1),
        || {
            format!(
                "after the scroll to the block's middle, R3's drawn cursor must lie wholly inside \
                 the viewport, and R3's and R4's scrollY must stay at set1 {set1:?}, the scroll \
                 R2 set. R3 is {}; R4 is {}",
                sl_text(r("R3")),
                sl_text(r("R4"))
            )
        },
    );

    pt_check(
        &mut failures,
        "SL3",
        reading("R5").is_some_and(|r5| r5.slot_top + r5.slot_height <= FR_TOLERANCE_PX),
        || {
            format!(
                "premise: R5, scrolled past the block, must hold the slot wholly above the \
                 viewport; it is {}",
                sl_text(r("R5"))
            )
        },
    );
    pt_check(
        &mut failures,
        "SL3",
        reading("R6").is_some_and(|r6| near(r6.slot_height, SL_BLOCK_ROWS as f64 * r6.cell))
            && held("R6", set2)
            && c1 == SL_BLOCK_LAST as i64,
        || {
            format!(
                "scrolled past the block, R6's slot must stay {SL_BLOCK_ROWS} cells tall, its \
                 scrollY at set2 {set2:?}, and C1, the cursor's line, must be {SL_BLOCK_LAST}, \
                 the unit's last; C1 is {c1} and R6 is {}",
                sl_text(r("R6"))
            )
        },
    );

    pt_check(&mut failures, "SL4", c2 == SL_BLOCK_FENCE as i64, || {
        format!(
            "premise: after `k` from line {SL_BLOCK_LAST}, C2 must be {SL_BLOCK_FENCE}; it is {c2}"
        )
    });
    pt_check(
        &mut failures,
        "SL4",
        reading("R7").is_some_and(SlReading::cursor_in_view)
            && reading("R7")
                .zip(set2)
                .is_some_and(|(r7, set2)| r7.scroll_y < set2 - FR_TOLERANCE_PX),
        || {
            format!(
                "after `k`, R7's drawn cursor must lie wholly inside the viewport and its scrollY \
                 be below set2 {set2:?}, the page scrolled back to the cursor; R7 is {}",
                sl_text(r("R7"))
            )
        },
    );

    let fit_views = log.views_between(win, 6, 7);
    pt_check(
        &mut failures,
        "SL5",
        f0[0] == SL_FIT_LINE as i64
            && fit_views >= 1
            && scrolled_to("R8")
            && reading("R8").is_some_and(|r8| r8.slot_top < 0.0 && r8.slot_top > -r8.cell),
        || {
            format!(
                "premise: F0's line must be {SL_FIT_LINE}, R8's scrollY must be its script's \
                 target {:?}, so the document's end did not clamp the scroll, R8 must hold the \
                 slot's first row cut by the viewport's top, and at least one view of window {win} \
                 must be forwarded between M6 and M7; F0 is {f0:?}, {fit_views} views were \
                 forwarded, and R8 is {}",
                r("R8").target,
                sl_text(r("R8"))
            )
        },
    );
    let presented: Vec<&FrLine> = log
        .fr
        .segment(win, 7)
        .into_iter()
        .filter(|line| {
            line.call == "present" || line.call == "swap-present" || line.call == "patch-present"
        })
        .collect();
    pt_check(
        &mut failures,
        "SL5",
        presented.is_empty() && f1 == f0,
        || {
            format!(
                "a scroll into a unit that fits must have core ask no slice: no present of \
                 window {win} between M6 and M7, and F1 {f1:?} equal to F0 {f0:?}, [line('.'), \
                 line('w0')]. The presents are [{}]",
                fr_text(&presented)
            )
        },
    );

    let middle_views = log.views_between(win, 1, 3);
    pt_check(&mut failures, "SL6", middle_views == 1, || {
        format!(
            "one scroll to the block's middle and a stretch with no key must forward exactly one \
             view of window {win} between M1 and M3; {middle_views} were forwarded"
        )
    });

    pt_check(
        &mut failures,
        "SL7",
        w0[0] == SL_WHEEL_LINE as i64
            && reading("R9")
                .zip(reading("R10"))
                .is_some_and(|(r9, r10)| r10.scroll_y > r9.scroll_y && r10.slot_top < 0.0),
        || {
            format!(
                "premise: W0's line must be {SL_WHEEL_LINE}, and the wheel must scroll the page \
                 down and the unit's first row above the viewport: W0 is {w0:?}, R9 is {} and \
                 R10 is {}",
                sl_text(r("R9")),
                sl_text(r("R10"))
            )
        },
    );
    let wheel_views = log.views_between(win, 8, 9);
    pt_check(&mut failures, "SL7", wheel_views >= 1 && w1 == w0, || {
        format!(
            "the wheel over the page must forward a view of window {win} between M8 and M9 and \
             move no cursor: {wheel_views} views were forwarded, and W1 {w1:?} must equal W0 \
             {w0:?}, [line('.'), line('w0')]"
        )
    });

    let held: Vec<&FrLine> = log
        .fr
        .segment(win, 11)
        .into_iter()
        .filter(|line| line.slot("height").is_some() && line.hidden() == Some(vec![SL_BLOCK_UNIT]))
        .collect();
    let grid_rows = reading("R1").map_or(0.0, |r1| r1.grid_rows);
    pt_check(
        &mut failures,
        "SL9",
        held.len() as f64 >= grid_rows && grid_rows > 0.0,
        || {
            format!(
                "premise: holding j down the block from line {SL_BLOCK_ROW_LINE}, {} keys past \
                 R1's {grid_rows} grid rows, must give at least as many active-range readings of \
                 window {win} hiding {SL_BLOCK_UNIT} between M10 and M11 as R1 has grid rows; \
                 there are {}",
                SLA_HOLD_EXTRA,
                held.len()
            )
        },
    );
    let blank: Vec<&&FrLine> = held
        .iter()
        .filter(|line| !line.has_cursor() || line.rows().is_none_or(|rows| rows.contains(&"")))
        .collect();
    pt_check(&mut failures, "SL9", blank.is_empty(), || {
        format!(
            "holding j down the block, every reading of window {win} between M10 and M11 that \
             hides {SL_BLOCK_UNIT} must draw a cursor and every row of the window with text, \
             since every block row from line {SL_BLOCK_ROW_LINE} down holds some; of {} \
             readings, these drew no cursor or an empty row: [{}]",
            held.len(),
            blank
                .iter()
                .map(|line| line.text())
                .collect::<Vec<_>>()
                .join("; ")
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.fr.path.display(),
        failures.join("\n")
    );
}

// --- B: a restored edit pane that edits in place -----------------------------------------------

/// The markers [`SLB_BODY`] writes to stderr, in order; each splits the cage log.
const SLB_MARKERS: [&str; 2] = ["SLB_M1_QUIT", "SLB_M2_RESTORED"];

/// What each of [`SLB_BODY`]'s exit codes means, for failure messages.
const SLB_CODES: &str = "Exit 11: an app died before it was ready for input; the label on \
     stderr names the run. Exit 16: page script S did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it. Exit 32: run 2's Neovim did not answer readback R.";

/// The label [`SLB_SCRIPT`] answers with.
const SLB_LABEL: &str = "S";

/// The page script [`SLB_BODY`] runs in run 2's page, before `@LABEL@` is filled in. It answers,
/// as JSON, the units whose tagged element computes `display: none`, each slot row's text with
/// trailing white space removed, the slot's top and height in the viewport, `null` with no slot,
/// and `innerHeight`.
const SLB_SCRIPT: &str = r#"(function () {
  var first = document.body.firstChild;
  var key = first && first.nodeType === Node.ELEMENT_NODE ? first.getAttribute('data-wolf-key') : null;
  var unitOf = function (e) {
    var m = /^(\d+-\d+) (\S+)$/.exec(e.getAttribute('data-wolf-unit') || '');
    return m && m[2] === key ? m[1] : null;
  };
  var hidden = Array.prototype.filter.call(document.querySelectorAll('[data-wolf-unit]'),
    function (e) { return unitOf(e) !== null && getComputedStyle(e).display === 'none'; })
    .map(unitOf);
  var rows = Array.prototype.map.call(document.querySelectorAll('.wolf-slot .wolf-row'),
    function (e) { return e.textContent.replace(/\s+$/, ''); });
  var slot = document.querySelector('.wolf-slot');
  var box = slot ? slot.getBoundingClientRect() : null;
  return JSON.stringify({ label: '@LABEL@', target: null, reading: {
    hidden: hidden, rows: rows, slot: box ? { top: box.top, height: box.height } : null,
    innerHeight: window.innerHeight } });
})()"#;

/// One [`SLB_SCRIPT`] answer.
#[derive(Debug)]
struct SlbReading {
    /// The hidden units.
    hidden: Vec<String>,
    /// Each slot row's text, trimmed at the end.
    rows: Vec<String>,
    /// The slot's top and height in the viewport, `None` with no slot.
    slot: Option<(f64, f64)>,
    /// `innerHeight`.
    inner_height: f64,
}

impl SlbReading {
    /// Parses an [`SLB_SCRIPT`] answer's raw JSON, `None` when it holds no such reading.
    fn parse(raw: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(raw).ok()?;
        let reading = &value["reading"];
        let strings = |v: &Value| {
            v.as_array()?
                .iter()
                .map(|s| s.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        };
        let slot = &reading["slot"];
        let slot = if slot.is_null() {
            None
        } else {
            Some((slot["top"].as_f64()?, slot["height"].as_f64()?))
        };
        Some(Self {
            hidden: strings(&reading["hidden"])?,
            rows: strings(&reading["rows"])?,
            slot,
            inner_height: reading["innerHeight"].as_f64()?,
        })
    }

    /// Whether the slot lies wholly inside the viewport, within [`FR_TOLERANCE_PX`].
    fn slot_in_view(&self) -> bool {
        self.slot.is_some_and(|(top, height)| {
            top >= -FR_TOLERANCE_PX && top + height <= self.inner_height + FR_TOLERANCE_PX
        })
    }
}

/// Body of [`a_restored_edit_in_place_pane_shows_its_cursors_unit_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Run 1 opens [`SL_DOC_FILE`] on [`SL_RESTORED_LINE`], toggles it in place and quits; M1. Run 2
/// relaunches in the same cage with the same state; after the page's settle, S, M2, then read R.
/// S comes before R, since R's typed command line presents the window with no cursor.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and `quit_app`'s 241 and 242
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | page script S did not run, as [`SL_HELPERS`]' `page_script` exits |
/// | `32` | Neovim did not answer readback R |
const SLB_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome restored edit-in-place smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $SL_DOC"
nvim_ex "call cursor($SL_RESTORED, 1)"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
quit_app "wolf-gnome restored edit-in-place smoke run 1"
echo "$SLB_M1" >&2

# --- Run 2: the restore --------------------------------------------------------
"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome restored edit-in-place smoke run 2"
sleep "$RESTORE_SETTLE"
sleep "$FR_PAGE_SETTLE"
page_script "$SLB_S"
echo "$SLB_M2" >&2
read_back "$SLB_R" "[line('.'), winwidth(0), winheight(0), win_getid()]" 32

hsend quit
exit 0
"#;

/// **A relaunch restores an edit pane that edits in place, its cursor far down a long document,
/// showing its page with the cursor's unit raw and in view, its grid at the page's size.**
///
/// ## The scenario
///
/// Two launches in one cage with one state directory, the first through [`POINTER_PREAMBLE`],
/// with `ACTIVE_RANGE_LOG_ENV` and [`SMOKE_PAGE_SCRIPT_ENV`] set. Run 1 saves the pane editing in
/// place with its cursor on [`SL_RESTORED_LINE`]; run 2 restores it. S is run 2's page as
/// [`SLB_SCRIPT`] reads it once the page has settled. R reads `[line('.'), winwidth(0),
/// winheight(0), win_getid()]` in run 2, and only the active-range lines of the window it names
/// between the markers are read: run 2's.
///
/// ## Assertions
///
/// Preconditions panic first.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`sl_body`]'s unit table is [`sl_units`]; the scenario ran; R exists; each marker is one whole line of the cage log, in order; every active-range and page-script line parses; S has one answer, from R's window, that parses; R's line is [`SL_RESTORED_LINE`] and its `[winwidth, winheight]` is the window's last active-range line's `[cell.columns, cell.rows]` | precondition |
/// | SL8 | S hides exactly [`SL_RESTORED_UNIT`], its slot's rows are `["After paragraph 38.", ""]`, and its slot lies wholly inside the viewport, within [`FR_TOLERANCE_PX`] | discriminator |
///
/// ## Premises
///
/// - A saved edit pane's cursor and its edit-in-place setting are restored with its tab, which
///   R's line and S's slot check on every run.
#[test]
fn a_restored_edit_in_place_pane_shows_its_cursors_unit_under_cage() {
    const SMOKE: &str = "a_restored_edit_in_place_pane_shows_its_cursors_unit_under_cage";

    assert_sl_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_sl_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_sl_b_unused.png");
    let r_path = runtime_dir.join("wolf_gnome_sl_b_r.txt");
    clear_evidence(&r_path, SMOKE);
    let s_path = runtime_dir.join(format!("wolf_gnome_sl_b_{SLB_LABEL}.js"));
    std::fs::write(&s_path, SLB_SCRIPT.replace("@LABEL@", SLB_LABEL)).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: failed to write the script {}: {e}",
            s_path.display()
        )
    });

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{SLB_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("SLB_S", &s_path)
        .env("SL_DOC", SL_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("SL_RESTORED", SL_RESTORED_LINE.to_string())
        .env("SLB_R", &r_path);
    for (n, marker) in SLB_MARKERS.iter().enumerate() {
        cmd.env(format!("SLB_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless restored edit-in-place scenario");
    if !status
        .code()
        .is_some_and(|code| SLB_EXITS.contains(&code) || code == GK_PAGE_SCRIPT_EXIT)
    {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&r_path],
        codes: SLB_CODES,
    };
    evidence.require(&[&r_path], "R");
    let restored = read_ints(&r_path, 4, SMOKE);
    let win = restored[3];
    let log = SlLog::read(SMOKE, &runtime_dir, &SLB_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: R [line, width, height, window] {restored:?}");
    let shown = log.fr.segment(win, 2).last().copied();
    let grid = shown.and_then(FrLine::grid);
    assert!(
        restored[0] == SL_RESTORED_LINE as i64 && grid.is_some_and(|grid| restored[1..3] == grid),
        "{SMOKE}: precondition: run 2's cursor must be on line {SL_RESTORED_LINE}, where run 1 \
         left it, and its [winwidth, winheight] the page's [cell.columns, cell.rows] {grid:?}, \
         so the grid has the page's size; R [line, width, height, window] is {restored:?} and \
         the window's last reading of run 2 is {}. Another line means the restored cursor was \
         lost or applied against another grid",
        shown.map_or_else(|| "none".to_owned(), FrLine::text)
    );

    let answer = log.answer(SMOKE, SLB_LABEL);
    assert_eq!(
        answer.win, win,
        "{SMOKE}: precondition: S must run in window {win}'s page, R's, in a lone pane"
    );
    let page = SlbReading::parse(&answer.raw).unwrap_or_else(|| {
        panic!(
            "{SMOKE}: precondition: S must answer the hidden units, the slot's rows and box and \
             innerHeight; it answered {}",
            answer.raw
        )
    });

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let paragraph = vec![sl_line(SL_RESTORED_LINE), String::new()];
    pt_check(
        &mut failures,
        "SL8",
        page.hidden == [SL_RESTORED_UNIT] && page.rows == paragraph && page.slot_in_view(),
        || {
            format!(
                "after the relaunch, run 2's page of window {win}, read once it settled, must \
                 hide exactly {SL_RESTORED_UNIT}, hold {paragraph:?} in its slot's rows, and have \
                 the slot wholly inside the viewport, within {FR_TOLERANCE_PX} px; it hides \
                 {:?}, its rows are {:?}, and its slot's (top, height) in the viewport is {:?} \
                 against an innerHeight of {}. Run 2's active-range lines are [{}]",
                page.hidden,
                page.rows,
                page.slot,
                page.inner_height,
                fr_text(&log.fr.segment(win, 2))
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.fr.path.display(),
        failures.join("\n")
    );
}

// --- GK: Vim's scroll commands -----------------------------------------------------------------

/// The Markdown buffer [`the_scroll_commands_scroll_the_page_under_cage`] edits in place. Its
/// name carries no asserted term.
const GK_DOC_FILE: &str = "gkdoc.md";

/// How many paragraphs [`gk_body`] holds.
const GK_PARAGRAPHS: u32 = 80;

/// The line of paragraph 10, where the scenario puts the cursor.
const GK_START_LINE: u32 = 19;

/// The code [`SL_HELPERS`]' `page_script` exits with when a page script did not run, which
/// [`SLA_EXITS`] holds.
pub(crate) const GK_PAGE_SCRIPT_EXIT: i32 = 16;

/// The text of [`GK_DOC_FILE`]: [`GK_PARAGRAPHS`] one-line paragraphs, each followed by a blank
/// line but the last, so paragraph `k` stands on line `2k - 1`.
fn gk_body() -> String {
    let paragraphs: Vec<String> = (1..=GK_PARAGRAPHS)
        .map(|k| format!("Scroll paragraph {k:02}."))
        .collect();
    paragraphs.join("\n\n")
}

/// The unit of the paragraph on `line` of [`gk_body`], as the readings name it.
fn gk_unit(line: u32) -> String {
    format!("{line}-{}", line + 1)
}

/// Panics as a premise of `smoke` unless [`gk_body`]'s units are each paragraph's line and the
/// blank line after it, and the last paragraph's line alone, which [`gk_unit`] names.
fn assert_gk_units(smoke: &str) {
    let table: Vec<(u32, u32)> = unit_table(&format!("{}\n", gk_body()))
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    let mut units: Vec<(u32, u32)> = (1..GK_PARAGRAPHS).map(|k| (2 * k - 1, 2 * k)).collect();
    units.push((2 * GK_PARAGRAPHS - 1, 2 * GK_PARAGRAPHS - 1));
    assert_eq!(
        table, units,
        "{smoke}: premise: {GK_DOC_FILE}'s unit table must be the units the assertions name"
    );
}

/// The page script of the reading `@LABEL@`, which answers as one JSON string `metrics()`'s cell
/// height, `innerHeight`, `scrollY`, the root's `scrollHeight`, the hidden units, the slot's and
/// the drawn cursor's tops in the viewport, and the units the page shows at the middle of the
/// viewport's last whole row and of the row two above it. A height names the unit whose box, or
/// the slot, has the least top of those whose bottom lies below it, the rule the page's view
/// names a row by (`specs/edit-in-place-page.md#the-view`).
const GK_SCRIPT_TEMPLATE: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var m = logic ? logic.metrics() : null;
  var first = document.body.firstChild;
  var key = first && first.nodeType === Node.ELEMENT_NODE
    ? first.getAttribute('data-wolf-key') : null;
  var unitOf = function (e) {
    var r = /^(\d+-\d+) (\S+)$/.exec(e.getAttribute('data-wolf-unit'));
    return r && r[2] === key ? r[1] : null;
  };
  var tagged = Array.prototype.filter.call(
    document.querySelectorAll('[data-wolf-unit]'), function (e) { return unitOf(e) !== null; });
  var hidden = tagged.filter(function (e) {
    return getComputedStyle(e).display === 'none';
  }).map(unitOf);
  var boxes = tagged.filter(function (e) {
    return getComputedStyle(e).display !== 'none';
  }).map(function (e) {
    var r = e.getBoundingClientRect();
    return { unit: unitOf(e), top: r.top, bottom: r.bottom };
  });
  var slot = document.querySelector('.wolf-slot');
  var slotBox = slot ? slot.getBoundingClientRect() : null;
  if (slotBox && hidden.length === 1) {
    boxes.push({ unit: hidden[0], top: slotBox.top, bottom: slotBox.bottom });
  }
  var shownAt = function (y) {
    var best = null;
    boxes.forEach(function (b) {
      if (b.bottom > y && (best === null || b.top < best.top)) { best = b; }
    });
    return best ? best.unit : null;
  };
  var cursor = slot ? slot.querySelector('.wolf-cursor') : null;
  var n = m ? Math.max(1, Math.floor(window.innerHeight / m.height)) : 0;
  var reading = m ? {
    cell: m.height,
    viewport: window.innerHeight,
    scrollY: window.scrollY,
    scrollHeight: document.documentElement.scrollHeight,
    hidden: hidden,
    slotTop: slotBox ? slotBox.top : null,
    cursorTop: cursor ? cursor.getBoundingClientRect().top : null,
    bottom: shownAt((n - 0.5) * m.height),
    higher: shownAt((n - 2.5) * m.height)
  } : null;
  return JSON.stringify({ label: '@LABEL@', target: null, reading: reading });
})()"#;

/// One reading a [`GK_SCRIPT_TEMPLATE`] script answered.
#[derive(Debug)]
struct GkReading {
    /// `metrics()`'s cell height.
    cell: f64,
    /// `innerHeight`.
    viewport: f64,
    /// `scrollY`.
    scroll_y: f64,
    /// The root's `scrollHeight`.
    scroll_height: f64,
    /// The hidden units, each `F-L`.
    hidden: Vec<String>,
    /// The slot's top in the viewport, `None` with no slot.
    slot_top: Option<f64>,
    /// The drawn cursor's top in the viewport, `None` with no cursor.
    cursor_top: Option<f64>,
    /// The unit shown at the middle of the viewport's last whole row.
    bottom: Option<String>,
    /// The unit shown two rows above that.
    higher: Option<String>,
}

impl GkReading {
    /// Parses the reading of a page-script answer's raw JSON, `None` for `null` or anything else
    /// that is no reading.
    fn parse(raw: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(raw).ok()?;
        let r = &value["reading"];
        let number = |key: &str| r[key].as_f64();
        let unit = |key: &str| r[key].as_str().map(str::to_owned);
        Some(Self {
            cell: number("cell")?,
            viewport: number("viewport")?,
            scroll_y: number("scrollY")?,
            scroll_height: number("scrollHeight")?,
            hidden: r["hidden"]
                .as_array()?
                .iter()
                .map(|u| u.as_str().map(str::to_owned))
                .collect::<Option<_>>()?,
            slot_top: number("slotTop"),
            cursor_top: number("cursorTop"),
            bottom: unit("bottom"),
            higher: unit("higher"),
        })
    }

    /// The page's maximum scroll.
    fn scroll_max(&self) -> f64 {
        self.scroll_height - self.viewport
    }
}

/// The readings [`GK_BODY`] has the page answer, in order.
const GK_READINGS: [&str; 4] = ["R1", "R2", "R3", "R4"];

/// The markers [`GK_BODY`] writes to stderr, in order; each splits the cage log.
const GK_MARKERS: [&str; 4] = ["GK_M1_ARRIVED", "GK_M2_ZT", "GK_M3_CTRL_D", "GK_M4_L"];

/// What each of [`GK_BODY`]'s exit codes means, for failure messages.
const GK_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it.";

/// Body of [`the_scroll_commands_scroll_the_page_under_cage`], appended to [`POINTER_PREAMBLE`],
/// [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`GK_DOC_FILE`] on [`GK_START_LINE`] and toggle it in place; R1, M1. Type `zt`; R2, M2.
/// Type Ctrl+D; R3, M3. Type `L`; R4, M4. Each reading follows a settle, which also lets the view
/// the page answers after it presents reach Neovim before the next key.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
const GK_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome scroll-command smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $GK_DOC"
nvim_ex "call cursor($GK_START, 1)"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
page_script "$GK_R1"
echo "$GK_M1" >&2

wtype -- zt
sleep "$EXCHANGE_SETTLE"
page_script "$GK_R2"
echo "$GK_M2" >&2

wtype -M ctrl -k d -m ctrl
sleep "$EXCHANGE_SETTLE"
page_script "$GK_R3"
echo "$GK_M3" >&2

wtype -- L
sleep "$EXCHANGE_SETTLE"
page_script "$GK_R4"
echo "$GK_M4" >&2

hsend quit
exit 0
"#;

/// **Vim's scroll commands in an edit-in-place page: `zt` scrolls the cursor's row to the
/// viewport's top, Ctrl+D scrolls the page about half its viewport and moves the cursor into a
/// later unit, which turns raw, and `L` moves the cursor into the unit the page shows at its
/// viewport's bottom (`specs/edit-in-place.md#vims-scroll-commands`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`GK_BODY`] walks [`GK_DOC_FILE`] through its keys, the page
/// answering [`GK_READINGS`] in turn and [`GK_MARKERS`] splitting the cage log. The window is the
/// one R1's answer names. "Unit `u` at height `y`" is the unit [`GK_SCRIPT_TEMPLATE`] names
/// there; "the last row's unit" is the one at the middle of the viewport's last whole row.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`gk_body`]'s unit table is the paragraphs' units; the scenario ran; each marker is one whole line of the cage log, in order; every page-script line parses; each reading has one answer, all from one window, and each answer holds a reading | precondition |
/// | — | R1 hides paragraph 10's unit, its drawn cursor's top lies at least a cell below the viewport's top, and the page can scroll that row to its top | premise |
/// | GK1 | R2's drawn cursor's top lies in `[0, 1)` px of the viewport's top | discriminator |
/// | — | R2's page has a viewport of room below its scroll | premise |
/// | GK2 | R3's `scrollY` lies at least half the viewport less a cell below R2's, and R3 hides one unit, later than R2's, with a drawn cursor | discriminator |
/// | — | R3's last row's unit is neither R3's hidden unit nor the unit two rows higher | premise |
/// | GK3 | R4 hides exactly R3's last row's unit, with the drawn cursor on its first row | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - The page can scroll paragraph 10's row to its top and has room below for Ctrl+D: R1's and
///   R2's premise rows check it on every run.
#[test]
fn the_scroll_commands_scroll_the_page_under_cage() {
    const SMOKE: &str = "the_scroll_commands_scroll_the_page_under_cage";

    assert_gk_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(GK_DOC_FILE, &gk_body())]);
    let out_png = runtime_dir.join("wolf_gnome_gk_unused.png");
    let scripts: Vec<(&str, PathBuf)> = GK_READINGS
        .iter()
        .map(|&label| {
            let path = runtime_dir.join(format!("wolf_gnome_gk_{label}.js"));
            std::fs::write(&path, GK_SCRIPT_TEMPLATE.replace("@LABEL@", label)).unwrap_or_else(
                |e| {
                    panic!(
                        "{SMOKE}: failed to write the script {}: {e}",
                        path.display()
                    )
                },
            );
            (label, path)
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{GK_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("GK_DOC", GK_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("GK_START", GK_START_LINE.to_string());
    for (label, path) in &scripts {
        cmd.env(format!("GK_{label}"), path);
    }
    for (n, marker) in GK_MARKERS.iter().enumerate() {
        cmd.env(format!("GK_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless scroll-command scenario");
    if status.code() != Some(GK_PAGE_SCRIPT_EXIT) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }
    assert!(
        status.success(),
        "{SMOKE}: the scenario exited {status}. {GK_CODES}"
    );

    // --- Preconditions ----------------------------------------------------------------
    let log = SlLog::read(SMOKE, &runtime_dir, &GK_MARKERS);
    log.print(SMOKE);
    let r = |label: &str| log.answer(SMOKE, label);
    let win = r("R1").win;
    let others: Vec<(&str, i64)> = log
        .answers
        .iter()
        .filter(|a| a.win != win)
        .map(|a| (a.label.as_str(), a.win))
        .collect();
    assert!(
        others.is_empty(),
        "{SMOKE}: precondition: every page script must run in window {win}'s page, R1's, in a \
         lone pane; these ran elsewhere: {others:?}"
    );
    let reading = |label: &str| {
        GkReading::parse(&r(label).raw).unwrap_or_else(|| {
            panic!(
                "{SMOKE}: precondition: {label} must hold a reading, the page logic answering its \
                 cell; it answered {}",
                r(label).raw
            )
        })
    };
    let [r1, r2, r3, r4] = GK_READINGS.map(reading);

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    let start = gk_unit(GK_START_LINE);
    pt_check(
        &mut failures,
        "GK1",
        r1.hidden == [start.as_str()]
            && r1.cursor_top.is_some_and(|top| {
                top >= r1.cell && r1.scroll_y + top <= r1.scroll_max() + FR_TOLERANCE_PX
            }),
        || {
            format!(
                "premise: R1 must hide {start}, the cursor's unit, its drawn cursor's top lying \
                 at least a cell below the viewport's top and within the page's maximum scroll \
                 {} of it; R1 is {r1:?}",
                r1.scroll_max()
            )
        },
    );
    pt_check(
        &mut failures,
        "GK1",
        r2.cursor_top.is_some_and(|top| (0.0..1.0).contains(&top)),
        || {
            format!(
                "after zt, R2's drawn cursor's top must lie in [0, 1) px of the viewport's top; \
                 it is {:?}, and R1's was {:?}. A top unchanged is a zt that scrolled no page; R2 \
                 is {r2:?}",
                r2.cursor_top, r1.cursor_top
            )
        },
    );

    let rise = r2.viewport / 2.0 - r2.cell;
    pt_check(
        &mut failures,
        "GK2",
        r2.scroll_y + r2.viewport <= r2.scroll_max(),
        || {
            format!(
                "premise: R2's page must have a viewport of room below its scroll, so Ctrl+D's \
                 scroll is not clamped; R2 is {r2:?}"
            )
        },
    );
    let first_line = |unit: &str| unit.split('-').next().and_then(|f| f.parse::<u32>().ok());
    let later = r3.hidden.len() == 1
        && first_line(&r3.hidden[0]).is_some_and(|f| f > GK_START_LINE)
        && r3.cursor_top.is_some();
    pt_check(
        &mut failures,
        "GK2",
        r3.scroll_y - r2.scroll_y >= rise && later,
        || {
            format!(
                "after Ctrl+D, R3's scrollY must lie at least half the viewport less a cell, \
                 {rise} px, below R2's {}, and R3 must hide one unit later than {start}, with a \
                 drawn cursor; R3 scrolled {} px and hides {:?}. 0 px is a Ctrl+D that moved no \
                 page; R3 is {r3:?}",
                r2.scroll_y,
                r3.scroll_y - r2.scroll_y,
                r3.hidden
            )
        },
    );

    let bottom = r3.bottom.clone();
    pt_check(
        &mut failures,
        "GK3",
        bottom.is_some() && bottom != r3.higher && r3.hidden.first() != bottom.as_ref(),
        || {
            format!(
                "premise: R3's last row's unit must be neither its hidden unit nor the unit two \
                 rows higher, so an L two rows short lands elsewhere; R3 is {r3:?}"
            )
        },
    );
    let on_first_row = r4
        .cursor_top
        .zip(r4.slot_top)
        .is_some_and(|(cursor, slot)| near(cursor, slot));
    pt_check(
        &mut failures,
        "GK3",
        bottom.as_ref().is_some_and(|b| r4.hidden == [b.as_str()]) && on_first_row,
        || {
            format!(
                "after L, R4 must hide {bottom:?}, the unit R3 showed at its viewport's last \
                 whole row, with the drawn cursor on its first row, the slot's top; R4 hides {:?} \
                 with the cursor's top {:?} and the slot's {:?}. {:?} is the unit two rows \
                 higher; R4 is {r4:?}",
                r4.hidden, r4.cursor_top, r4.slot_top, r3.higher
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.fr.path.display(),
        failures.join("\n")
    );
}

// --- FV: a selection across a unit's end -------------------------------------------------------

/// The page script of the reading `@LABEL@`, which answers as one JSON string each slot row's
/// `data-row` and the computed `backgroundColor` of each of its runs that paints one.
const FV_SCRIPT_TEMPLATE: &str = r#"(function () {
  var rows = Array.prototype.map.call(document.querySelectorAll('.wolf-slot .wolf-row'),
    function (row) {
      var painted = Array.prototype.map.call(row.children, function (run) {
        return getComputedStyle(run).backgroundColor;
      }).filter(function (bg) { return bg !== 'rgba(0, 0, 0, 0)'; });
      return [row.getAttribute('data-row'), painted];
    });
  return JSON.stringify({ label: '@LABEL@', target: null, reading: rows });
})()"#;

/// The readings [`FV_BODY`] has the page answer, in order.
const FV_READINGS: [&str; 2] = ["R1", "R2"];

/// The markers [`FV_BODY`] writes to stderr, in order; each splits the cage log.
const FV_MARKERS: [&str; 3] = ["FV_M1_BEFORE_V", "FV_M2_AFTER_J", "FV_M3_AFTER_ESC"];

/// What [`FV_BODY`]'s exit code means, for failure messages.
const FV_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it.";

/// Body of [`a_selection_across_a_units_end_shows_both_units_raw_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`FR_DOC_FILE`] on line 3 and toggle it in place; have Neovim write V with no wait of
/// its own. Move to line 61, then 49; R1, M1. Type `v`, then `j`; R2, M2. Press Escape; M3.
/// Each step follows a settle, and V stands before `v`, since a typed command line ends Visual
/// mode.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
const FV_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome selection smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $FR_DOC"
nvim_ex "call cursor(3, 1)"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid(), synIDattr(synIDtrans(hlID('Visual')), 'bg#')], '$FV_V')"
sleep "$MOVE_SETTLE"

nvim_ex "call cursor(61, 1)"
sleep "$MOVE_SETTLE"
nvim_ex "call cursor(49, 1)"
sleep "$MOVE_SETTLE"
page_script "$FV_R1"
echo "$FV_M1" >&2

wtype -- v
sleep "$MOVE_SETTLE"
wtype -- j
sleep "$MOVE_SETTLE"
page_script "$FV_R2"
echo "$FV_M2" >&2

wtype -k Escape
sleep "$MOVE_SETTLE"
echo "$FV_M3" >&2

hsend quit
exit 0
"#;

/// `#rrggbb` as the `rgb(r, g, b)` a computed `backgroundColor` reads, `None` for anything else.
pub(crate) fn fv_rgb(hex: &str) -> Option<String> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6)?;
    let channel = |i: usize| u8::from_str_radix(digits.get(i..i + 2)?, 16).ok();
    Some(format!(
        "rgb({}, {}, {})",
        channel(0)?,
        channel(2)?,
        channel(4)?
    ))
}

/// Each slot row's `data-row` and its runs' painted backgrounds, from a [`FV_SCRIPT_TEMPLATE`]
/// answer's raw JSON; `None` when it holds no such list.
fn fv_rows(raw: &str) -> Option<Vec<(String, Vec<String>)>> {
    let value: Value = serde_json::from_str(raw).ok()?;
    value["reading"]
        .as_array()?
        .iter()
        .map(|row| {
            let row = row.as_array()?;
            let painted = row
                .get(1)?
                .as_array()?
                .iter()
                .map(|bg| bg.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()?;
            Some((row.first()?.as_str()?.to_owned(), painted))
        })
        .collect()
}

/// **`v` then `j` across a unit's end in an edit-in-place page shows both units raw, the
/// selection drawn in `Visual`'s background in the rows, with no block above the upper unit
/// moving, and Escape renders the unit the cursor left (`specs/edit-in-place.md#the-refit`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`FV_BODY`] walks [`FR_DOC_FILE`] through its keys, the page
/// answering [`FV_READINGS`] in turn and [`FV_MARKERS`] splitting the cage log. V reads
/// `[win_getid(), synIDattr(synIDtrans(hlID('Visual')), 'bg#')]`, and only the active-range
/// lines of the window it names are read. "The reading before `v`" is the window's last reading
/// before M1, and "the readings from `v`" those between M1 and M3. "Presents" is
/// `edit_in_place_frames`' rule.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | `fr_body`'s unit table is [`fr_units`]; the scenario ran; V exists and names a window and a `#rrggbb` colour; each marker is one whole line of the cage log, in order; every active-range and page-script line parses; each reading has one answer from V's window, holding its rows | precondition |
/// | — | the reading before `v` hides `48-49`, scrolls past the page's top, and holds the slot whole and `50-51` and three cells below it in the viewport | premise |
/// | FV1 | the last reading to M2 hides exactly `48-49` and `50-51`, with the rows `["Filler paragraph 20.", "", "Filler paragraph 21.", ""]` and a slot 4 cells tall | discriminator |
/// | — | R1 paints no background in any slot row | premise |
/// | FV2 | R2's slot row `1`, line 49, the selected blank line, holds a run painting `Visual`'s background, and no other row holds one | discriminator |
/// | FV3 | in every reading from `v`, each unit whose last line is above 48 keeps the viewport top it had in the reading before `v` | discriminator |
/// | FV4 | the last reading to M3 presents `50-51` with `["Filler paragraph 21.", ""]`, `48-49` rendered | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc, and `edit_in_place_frames`' that `48-49` through `61` fit the
///   viewport together, which the premise row above checks on every run.
/// - Neovim draws a blank line inside a charwise selection as one cell in `Visual`, and no
///   `Visual` cell on the line holding the cursor at column 0 after `j`, measured on the pinned
///   Neovim with the probe command of
///   `notes/edit-in-place-measurements.md#visual-mode-across-two-units`. R1's premise row checks
///   that no run paints a background before `v`.
#[test]
fn a_selection_across_a_units_end_shows_both_units_raw_under_cage() {
    const SMOKE: &str = "a_selection_across_a_units_end_shows_both_units_raw_under_cage";

    assert_fr_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_fr_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_fv_unused.png");
    let v_path = runtime_dir.join("wolf_gnome_fv_v.txt");
    clear_evidence(&v_path, SMOKE);
    let scripts: Vec<(&str, PathBuf)> = FV_READINGS
        .iter()
        .map(|&label| {
            let path = runtime_dir.join(format!("wolf_gnome_fv_{label}.js"));
            std::fs::write(&path, FV_SCRIPT_TEMPLATE.replace("@LABEL@", label)).unwrap_or_else(
                |e| {
                    panic!(
                        "{SMOKE}: failed to write the script {}: {e}",
                        path.display()
                    )
                },
            );
            (label, path)
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{FV_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("FR_DOC", FR_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("FV_V", &v_path);
    for (label, path) in &scripts {
        cmd.env(format!("FV_{label}"), path);
    }
    for (n, marker) in FV_MARKERS.iter().enumerate() {
        cmd.env(format!("FV_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless selection scenario");
    if status.code() != Some(GK_PAGE_SCRIPT_EXIT) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&v_path],
        codes: FV_CODES,
    };
    evidence.require(&[&v_path], "V");
    let v = read_readback(&v_path, SMOKE);
    let v_lines: Vec<&str> = v.lines().collect();
    let win: Option<i64> = v_lines.first().and_then(|w| w.parse().ok());
    let visual = v_lines.get(1).and_then(|hex| fv_rgb(hex));
    let (Some(win), Some(visual)) = (win, visual) else {
        panic!(
            "{SMOKE}: precondition: V must hold a window handle and `Visual`'s background as \
             #rrggbb, one a line; it holds {v:?}"
        );
    };
    let log = SlLog::read(SMOKE, &runtime_dir, &FV_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: V {v_lines:?}; window {win}, Visual {visual}");
    let painted = |label: &str| {
        let answer = log.answer(SMOKE, label);
        assert_eq!(
            answer.win, win,
            "{SMOKE}: precondition: {label} must run in window {win}'s page, V's, in a lone pane"
        );
        fv_rows(&answer.raw).unwrap_or_else(|| {
            panic!(
                "{SMOKE}: precondition: {label} must answer the slot's rows and their painted \
                 backgrounds; it answered {}",
                answer.raw
            )
        })
    };
    let [r1, r2] = FV_READINGS.map(painted);

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let fr = &log.fr;

    let before_v = fr.last_before(win, 1);
    let above: Vec<String> = fr_units()
        .into_iter()
        .filter(|&(_, last)| last < 48)
        .map(|(first, last)| format!("{first}-{last}"))
        .collect();
    let set_up = before_v.is_some_and(|line| {
        let (Some(scroll), Some(viewport), Some(top), Some(height), Some(cell_h)) = (
            line.number("scroll"),
            line.number("viewport"),
            line.slot("top"),
            line.slot("height"),
            line.cell("height"),
        ) else {
            return false;
        };
        line.hidden() == Some(vec!["48-49"])
            && scroll > 0.0
            && top >= scroll - FR_TOLERANCE_PX
            && top + height <= scroll + viewport + FR_TOLERANCE_PX
            && line
                .top("50-51")
                .is_some_and(|t| t >= scroll - FR_TOLERANCE_PX)
            && line
                .top("52-53")
                .is_some_and(|t| t + 3.0 * cell_h <= scroll + viewport + FR_TOLERANCE_PX)
            && above.iter().all(|unit| line.top(unit).is_some())
    });
    pt_check(&mut failures, "FV3", set_up, || {
        format!(
            "premise: before `v`, window {win}'s last reading must hide 48-49, scroll past the \
             page's top, hold the slot whole and 50-51 and three cells below it in the viewport, \
             and give a top for every unit above line 48, so the selection's growth needs no \
             scroll and the blocks above it can be followed. It is {}",
            before_v.map_or_else(|| "none".to_owned(), FrLine::text)
        )
    });

    let after_j = fr.last_before(win, 2);
    let both = ["Filler paragraph 20.", "", "Filler paragraph 21.", ""];
    pt_check(
        &mut failures,
        "FV1",
        after_j.is_some_and(|line| {
            line.hidden() == Some(vec!["48-49", "50-51"])
                && line.rows().as_deref() == Some(&both[..])
                && line
                    .slot("height")
                    .zip(line.cell("height"))
                    .is_some_and(|(h, cell_h)| near(h, 4.0 * cell_h))
        }),
        || {
            format!(
                "after `v` then `j` from line 49, window {win}'s last reading must hide exactly \
                 48-49 and 50-51 with the rows {both:?} in a slot 4 cells tall: the selection's \
                 range runs from 48-49, the unit of its start, to 50-51, the cursor's. 50-51 \
                 alone hidden is the cursor's unit alone. The readings to M2 are [{}]",
                fr_text(&fr.segment(win, 2))
            )
        },
    );

    let unpainted: Vec<&(String, Vec<String>)> =
        r1.iter().filter(|(_, bgs)| !bgs.is_empty()).collect();
    pt_check(&mut failures, "FV2", unpainted.is_empty(), || {
        format!(
            "premise: before `v`, R1 must paint no background in any slot row, so a background \
             after `j` is the selection's; these rows paint one, as (data-row, backgrounds): \
             {unpainted:?}"
        )
    });
    let selected: Vec<&str> = r2
        .iter()
        .filter(|(_, bgs)| bgs.contains(&visual))
        .map(|(row, _)| row.as_str())
        .collect();
    pt_check(&mut failures, "FV2", selected == ["1"], || {
        format!(
            "after `v` then `j`, slot row 1, line 49, the selected blank line, must hold a run \
             painting `Visual`'s background {visual}, and no other row; the rows that hold one \
             are {selected:?}, from R2's rows as (data-row, backgrounds) {r2:?}"
        )
    });

    let from_v: Vec<&FrLine> = [2, 3].iter().flat_map(|&k| fr.segment(win, k)).collect();
    let moved: Vec<String> = from_v
        .iter()
        .flat_map(|line| {
            above.iter().filter_map(|unit| {
                let then = before_v.and_then(|b| b.view_top(unit));
                let now = line.view_top(unit);
                (!now.zip(then).is_some_and(|(now, then)| near(now, then)))
                    .then(|| format!("{unit} from {then:?} to {now:?}"))
            })
        })
        .collect();
    pt_check(&mut failures, "FV3", moved.is_empty(), || {
        format!(
            "from `v` through Escape, no unit above line 48, above the selection's upper unit, \
             may move in the viewport at any reading; these moved, each from its viewport top \
             before `v`: {moved:?}, a move of them all by one amount being a scroll. The \
             readings are [{}]",
            fr_text(&from_v)
        )
    });

    let escaped = fr.last_before(win, 3);
    let twenty_one = ["Filler paragraph 21.", ""];
    pt_check(
        &mut failures,
        "FV4",
        escaped
            .is_some_and(|line| line.presents("50-51", &twenty_one) && line.top("48-49").is_some()),
        || {
            format!(
                "after Escape, window {win}'s last reading must present 50-51 with \
                 {twenty_one:?}, the cursor's unit, with 48-49 rendered again; it is {}. 48-49 \
                 and 50-51 still hidden is a selection's range that outlived the mode",
                escaped.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.fr.path.display(),
        failures.join("\n")
    );
}

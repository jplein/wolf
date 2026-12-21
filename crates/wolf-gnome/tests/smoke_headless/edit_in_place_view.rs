//! The edit-in-place view smokes: an edit pane that edits in place hands its page's view to core,
//! so a scroll through an active range taller than the viewport shows the range's rows, scrolls
//! nothing in answer and settles, a unit that fits takes no slice, and the wheel scrolls the page
//! with no Neovim input; and a relaunch restores such a pane with its cursor's unit raw and in
//! view (`specs/edit-in-place.md#the-slice`).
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
//! Each script answers one reading, as JSON, in the task that ran it: the slot's top and height in
//! the viewport, `metrics()`'s cell height, columns and rows, `innerHeight`, `scrollY`, each drawn
//! row's top in the viewport and its text with trailing white space removed, and the drawn
//! cursor's top and height; `null` while no slot stands or `metrics()` answers none. A scrolling
//! script also answers the scroll it set, its target.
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
    fr_text, near, FrLine, FrLog, FR_HELPERS, FR_PAGE_SETTLE, FR_TOLERANCE_PX,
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
const SL_SCRIPT_PREFIX: &str = "wolf-smoke-page-script: ";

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
struct SlAnswer {
    /// The script's label.
    label: String,
    /// The window whose page ran it.
    win: i64,
    /// The scroll the script set, `None` for a reading script or a page with no slot.
    target: Option<f64>,
    /// The reading, `None` for `null`.
    reading: Option<SlReading>,
    /// The answer as the log holds it, for the readings lines.
    raw: String,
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
struct SlLog {
    /// The active-range lines, which also checks the markers.
    fr: FrLog,
    /// Each forwarded view's window and how many markers come before its line.
    views: Vec<(i64, usize)>,
    /// Every page-script answer, in order.
    answers: Vec<SlAnswer>,
}

impl SlLog {
    /// Reads `smoke`'s cage log in `runtime_dir`. Panics as a precondition as [`FrLog::read`]
    /// does, and unless every page-script line and view line parses.
    fn read(smoke: &str, runtime_dir: &Path, markers: &[&str]) -> Self {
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
                views.push((win, seen));
            } else if line.starts_with(SL_SCRIPT_PREFIX) {
                answers.push(parse_sl_answer(line).unwrap_or_else(|why| {
                    panic!("{smoke}: the page-script line {line:?} does not parse: {why}")
                }));
            }
        }
        Self { fr, views, answers }
    }

    /// The answer labelled `label`. Panics as a precondition unless there is exactly one.
    fn answer(&self, smoke: &str, label: &str) -> &SlAnswer {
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
            .filter(|&&(w, seen)| w == win && seen >= after && seen < before)
            .count()
    }

    /// Prints the active-range lines, the views and the answers on `<smoke> readings:` lines.
    fn print(&self, smoke: &str) {
        self.fr.print(smoke);
        for (win, seen) in &self.views {
            eprintln!("{smoke} readings: a view of window {win} after marker {seen}");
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
const SLA_MARKERS: [&str; 9] = [
    "SLA_M1_ARRIVED",
    "SLA_M2_MIDDLE",
    "SLA_M3_IDLE",
    "SLA_M4_PAST",
    "SLA_M5_K",
    "SLA_M6_BEFORE_FIT",
    "SLA_M7_FIT",
    "SLA_M8_BEFORE_WHEEL",
    "SLA_M9_WHEELED",
];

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
const SL_HELPERS: &str = r#"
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

hsend quit
exit 0
"#;

/// **An edit-in-place page scrolled through a code block taller than its viewport shows the
/// block's rows wherever it stops, scrolls nothing in answer, keeps the slot's height past the
/// block's end and follows `k` back; a unit that fits takes no slice; the exchange settles; and
/// the wheel scrolls the page and moves no cursor.**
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
/// | SL5 | no `present` or `swap-present` line of the window between M6 and M7, and F1 is F0 | discriminator |
/// | SL6 | exactly one view between M1 and M3 | discriminator |
/// | SL7 | at least one view between M8 and M9, and W1 is W0 | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - The page can scroll its slot wholly above the viewport and the unit that fits through it:
///   R5's and R8's premise rows check it on every run.
/// - A readback's command line presents the window with no cursor, so none stands between M1 and
///   M3, between M6 and M7, or between M8 and M9.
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
        .filter(|line| line.call == "present" || line.call == "swap-present")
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
     stderr names the run. Exit 32: run 2's Neovim did not answer readback R.";

/// Body of [`a_restored_edit_in_place_pane_shows_its_cursors_unit_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`FR_HELPERS`].
///
/// Run 1 opens [`SL_DOC_FILE`] on [`SL_RESTORED_LINE`], toggles it in place and quits; M1. Run 2
/// relaunches in the same cage with the same state; M2 after the page's settle, then read R.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and `quit_app`'s 241 and 242
///
/// | code | meaning |
/// | --- | --- |
/// | `32` | Neovim did not answer readback R |
const SLB_BODY: &str = r#"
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
/// with `ACTIVE_RANGE_LOG_ENV` set. Run 1 saves the pane editing in place with its cursor on
/// [`SL_RESTORED_LINE`]; run 2 restores it. R reads `[line('.'), winwidth(0), winheight(0),
/// win_getid()]` in run 2, and only the active-range lines of the window it names between the
/// markers are read: run 2's.
///
/// ## Assertions
///
/// Preconditions panic first.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`sl_body`]'s unit table is [`sl_units`]; the scenario ran; R exists; each marker is one whole line of the cage log, in order; every active-range line parses; R's line is [`SL_RESTORED_LINE`] and its `[winwidth, winheight]` is the last reading's `[cell.columns, cell.rows]` | precondition |
/// | SL8 | the window's last active-range line between M1 and M2 presents [`SL_RESTORED_UNIT`] with `["After paragraph 38.", ""]`, and its slot lies wholly inside the viewport, within [`FR_TOLERANCE_PX`] | discriminator |
///
/// ## Premises
///
/// - A saved edit pane's cursor and its edit-in-place setting are restored with its tab, which
///   R's line and the reading's slot check on every run.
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

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SLB_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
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
    if !status.code().is_some_and(|code| SLB_EXITS.contains(&code)) {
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
    let log = FrLog::read(SMOKE, &runtime_dir, &SLB_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: R [line, width, height, window] {restored:?}");
    let shown = log.segment(win, 2).last().copied();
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

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let paragraph = [sl_line(SL_RESTORED_LINE), String::new()];
    let paragraph: Vec<&str> = paragraph.iter().map(String::as_str).collect();
    let in_view = shown.is_some_and(|line| {
        let (Some(top), Some(height), Some(scroll), Some(viewport)) = (
            line.slot("top"),
            line.slot("height"),
            line.number("scroll"),
            line.number("viewport"),
        ) else {
            return false;
        };
        top - scroll >= -FR_TOLERANCE_PX && top + height - scroll <= viewport + FR_TOLERANCE_PX
    });
    pt_check(
        &mut failures,
        "SL8",
        shown.is_some_and(|line| line.presents(SL_RESTORED_UNIT, &paragraph)) && in_view,
        || {
            format!(
                "after the relaunch, window {win}'s last active-range line must present \
                 {SL_RESTORED_UNIT} with {paragraph:?}, its slot wholly inside the viewport; it \
                 is {}, its slot {}in view. Run 2's lines are [{}]",
                shown.map_or_else(|| "none".to_owned(), FrLine::text),
                if in_view { "" } else { "not " },
                fr_text(&log.segment(win, 2))
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.path.display(),
        failures.join("\n")
    );
}

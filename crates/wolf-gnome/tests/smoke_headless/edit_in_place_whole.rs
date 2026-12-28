//! The edit-in-place search-line smokes: while a search pattern is typed in an edit pane that
//! edits in place, its page stays rendered around a slot of the match's unit, whose rows are
//! Neovim's own from the match's row down, none drawn above the range, each placed where Neovim's
//! window shows it; `<Esc>` brings the page back to where it stood, and Return lands on the
//! match's unit and holds the page, the cursor's row where Neovim's window drew it
//! (`specs/page-search.md#the-landing-range`,
//! `specs/edit-in-place-page.md#page-rules`). A `:` substitute over the document shows the window
//! whole, and one on the cursor's line previews in the range's rows
//! (`specs/page-search.md#a-colon-line`).
//!
//! The observables are the cage log's lines and a readback the captive Neovim writes, as in
//! `edit_in_place_search`: the page answers each reading through the test-only page-script
//! action, and `page_presentation::ACTIVE_RANGE_LOG_ENV` makes the app log the page's active
//! range. Nothing is captured or OCRed.

use super::edit_in_place_frames::{near, FR_HELPERS, FR_PAGE_SETTLE, FR_TOLERANCE_PX};
use super::edit_in_place_view::{SlLog, GK_PAGE_SCRIPT_EXIT, SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::page_presentation::ACTIVE_RANGE_LOG_ENV;

/// The Markdown buffer the smoke edits in place. Its name carries no asserted term.
const EW_DOC_FILE: &str = "ewdoc.md";

/// How many paragraphs [`ew_body`] writes: enough below [`EW_ZEPHYR_PARAGRAPH`] that a hold of row
/// `0` on its unit is unclamped too, as R3's premise checks.
const EW_PARAGRAPHS: u32 = 80;

/// The paragraph of [`ew_body`] that holds the one `zephyr`, far below the first viewport.
const EW_ZEPHYR_PARAGRAPH: u32 = 45;

/// What the smoke types after `/`: a prefix of `zephyr`.
const EW_TYPED: &str = "zeph";

/// The word a row of the match's unit holds, which no other paragraph holds.
const EW_WORD: &str = "zephyr";

/// How far the cursor's row may stand from where the hold puts it beyond [`FR_TOLERANCE_PX`]:
/// the hold scrolls to a whole pixel, rounded.
const EW_ROUND_PX: f64 = 0.5;

/// The body of [`EW_DOC_FILE`], ending in a newline: [`EW_PARAGRAPHS`] one-line paragraphs, each
/// with a blank line after it but the last, so paragraph `k` is line `2k - 1`. Only paragraph
/// [`EW_ZEPHYR_PARAGRAPH`] holds [`EW_WORD`].
fn ew_body() -> String {
    let paragraphs: Vec<String> = (1..=EW_PARAGRAPHS)
        .map(|k| {
            let word = if k == EW_ZEPHYR_PARAGRAPH {
                EW_WORD
            } else {
                "plain"
            };
            format!("Paragraph {k:02} holds {word} words.")
        })
        .collect();
    format!("{}\n", paragraphs.join("\n\n"))
}

/// [`ew_body`]'s units, written out by hand: `(2k - 1)-(2k)` for each paragraph but the last, and
/// the last paragraph's line alone.
fn ew_units() -> Vec<(u32, u32)> {
    let mut units: Vec<(u32, u32)> = (1..EW_PARAGRAPHS).map(|k| (2 * k - 1, 2 * k)).collect();
    units.push((2 * EW_PARAGRAPHS - 1, 2 * EW_PARAGRAPHS - 1));
    units
}

/// The unit, `F-L`, of [`EW_ZEPHYR_PARAGRAPH`]'s line.
fn ew_zephyr_unit() -> String {
    let line = 2 * EW_ZEPHYR_PARAGRAPH - 1;
    format!("{line}-{}", line + 1)
}

/// The page script of the reading `@LABEL@`, which answers as one JSON string `scrollY`,
/// `innerHeight`, the root's `scrollHeight`, the cell's height while no fixed slot stands, the
/// units whose computed `display` is `none`, the range's slot's viewport top and bottom and its
/// cursor's viewport top, the fixed `.wolf-slot`'s viewport rect, whether its parent is a
/// `.wolf-slot`, and its rows' viewport tops and texts, the texts of the range's slot's own rows
/// outside the fixed slot and each one's `data-row`, top less the slot's top and text, whether
/// each point of a 5 by 5 grid of the viewport, 1 px in from its edges, lies in the fixed slot,
/// and the unit and slot of the element at each 4 px down the content column's centre. It then
/// runs `@AFTER@`. An element is tagged when its `data-wolf-unit` carries the key the body's first
/// node declares (`specs/preview.md#the-key`).
const EW_SCRIPT_TEMPLATE: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var first = document.body.firstChild;
  var key = first && first.nodeType === Node.ELEMENT_NODE ? first.getAttribute('data-wolf-key') : null;
  var unitOf = function (e) {
    var m = /^(\d+-\d+) (\S+)$/.exec(e.getAttribute('data-wolf-unit') || '');
    return m && m[2] === key ? m[1] : null;
  };
  var fixed = Array.prototype.filter.call(document.querySelectorAll('.wolf-slot'),
    function (s) { return getComputedStyle(s).position === 'fixed'; })[0] || null;
  var inFixed = function (e) { return !!(e && fixed && fixed.contains(e)); };
  var range = Array.prototype.filter.call(document.querySelectorAll('.wolf-slot'),
    function (s) { return getComputedStyle(s).position !== 'fixed'; })[0] || null;
  var hidden = Array.prototype.filter.call(document.querySelectorAll('[data-wolf-unit]'),
    function (e) { return unitOf(e) !== null && getComputedStyle(e).display === 'none'; })
    .map(unitOf);
  var w = window.innerWidth, h = window.innerHeight;
  var points = [];
  for (var i = 0; i < 5; i++) {
    for (var j = 0; j < 5; j++) {
      var e = document.elementFromPoint(1 + i * (w - 2) / 4, 1 + j * (h - 2) / 4);
      points.push(inFixed(e));
    }
  }
  var bs = getComputedStyle(document.body), bb = document.body.getBoundingClientRect();
  var x = bb.left + parseFloat(bs.paddingLeft) + (bb.width - parseFloat(bs.paddingLeft) - parseFloat(bs.paddingRight)) / 2;
  var column = [];
  for (var y = 2; y < h - 1; y += 4) {
    var c = document.elementFromPoint(x, y);
    var tagged = c ? c.closest('[data-wolf-unit]') : null;
    column.push([y, tagged ? unitOf(tagged) : null, !!(c && c.closest('.wolf-slot'))]);
  }
  var m = fixed === null && logic ? logic.metrics() : null;
  var rb = range ? range.getBoundingClientRect() : null;
  var cur = range ? range.querySelector('.wolf-cursor') : null;
  if (inFixed(cur)) { cur = null; }
  var fb = fixed ? fixed.getBoundingClientRect() : null;
  var reading = {
    scrollY: window.scrollY, innerHeight: h, innerWidth: w,
    scrollHeight: document.documentElement.scrollHeight,
    cell: m ? m.height : null, hidden: hidden,
    range: rb ? { top: rb.top, bottom: rb.bottom } : null,
    cursor: cur ? cur.getBoundingClientRect().top : null,
    fixed: fb ? {
      left: fb.left, top: fb.top, width: fb.width, height: fb.height,
      inSlot: !!(fixed.parentElement && fixed.parentElement.closest('.wolf-slot')),
      rows: Array.prototype.map.call(fixed.querySelectorAll('.wolf-row'), function (r) {
        return [r.getBoundingClientRect().top, r.textContent];
      })
    } : null,
    rangeRows: range ? Array.prototype.filter.call(range.querySelectorAll('.wolf-row'),
      function (r) { return !inFixed(r); }).map(function (r) { return r.textContent; }) : [],
    rangeAt: range ? Array.prototype.filter.call(range.querySelectorAll('.wolf-row'),
      function (r) { return !inFixed(r); }).map(function (r) {
        return [Number(r.getAttribute('data-row')), r.getBoundingClientRect().top - rb.top,
          r.textContent];
      }) : [],
    points: points, column: column
  };
  @AFTER@
  return JSON.stringify({ label: '@LABEL@', target: null, reading: reading });
})()"#;

/// The readings [`EW_BODY`] has the page answer, in order.
const EW_READINGS: [&str; 5] = ["R0", "R1", "R2", "R3a", "R3"];

/// The markers [`EW_BODY`] writes to stderr, in order; each splits the cage log.
const EW_MARKERS: [&str; 5] = [
    "EW_M1_ARRIVED",
    "EW_M2_TYPED",
    "EW_M3_ESCAPED",
    "EW_M4_TYPED_AGAIN",
    "EW_M5_RETURNED",
];

/// What [`EW_BODY`]'s exit code means, for failure messages.
const EW_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it.";

/// Body of [`a_search_line_frames_its_match_and_lands_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`EW_DOC_FILE`] on line 1 and toggle it in place; have Neovim write V; R0, M1. Type `/`
/// and [`EW_TYPED`]; R1, M2. Escape; R2, M3.
/// Type `/` and [`EW_TYPED`]; R3a, M4. Return; R3, M5. Each step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `16` | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
const EW_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome whole-window smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $EW_DOC"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid()], '$EW_V')"
sleep "$MOVE_SETTLE"
page_script "$EW_R0"
echo "$EW_M1" >&2

wtype -- "/$EW_TYPED"
sleep "$FR_PAGE_SETTLE"
page_script "$EW_R1"
echo "$EW_M2" >&2

wtype -k Escape
sleep "$FR_PAGE_SETTLE"
page_script "$EW_R2"
echo "$EW_M3" >&2

wtype -- "/$EW_TYPED"
sleep "$FR_PAGE_SETTLE"
page_script "$EW_R3a"
echo "$EW_M4" >&2

wtype -k Return
sleep "$FR_PAGE_SETTLE"
page_script "$EW_R3"
echo "$EW_M5" >&2

hsend quit
exit 0
"#;

/// The window shown whole as one [`EW_SCRIPT_TEMPLATE`] answer reads it.
#[derive(Debug)]
struct EwFixed {
    /// Its viewport rect as `(left, top, width, height)`.
    rect: (f64, f64, f64, f64),
    /// Whether its parent lies in another `.wolf-slot`.
    in_slot: bool,
    /// Each `.wolf-row`'s viewport top and text.
    rows: Vec<(f64, String)>,
}

/// One [`EW_SCRIPT_TEMPLATE`] answer.
#[derive(Debug)]
struct EwReading {
    /// `window.scrollY`.
    scroll_y: f64,
    /// `window.innerHeight`.
    inner_height: f64,
    /// `window.innerWidth`.
    inner_width: f64,
    /// The root's `scrollHeight`.
    scroll_height: f64,
    /// `metrics()`'s cell height, `None` while the fixed slot stands or with no metrics.
    cell: Option<f64>,
    /// The hidden units.
    hidden: Vec<String>,
    /// The range's slot's viewport top and bottom, `None` with none.
    range: Option<(f64, f64)>,
    /// The viewport top of the range's slot's cursor, outside the fixed slot, `None` with none.
    cursor: Option<f64>,
    /// The fixed slot, `None` with none.
    fixed: Option<EwFixed>,
    /// The texts of the range's slot's `.wolf-row`s outside the fixed slot.
    range_rows: Vec<String>,
    /// Each of those rows as its `data-row`, its top less the slot's top, and its text.
    range_at: Vec<(i64, f64, String)>,
    /// Whether each point of the 5 by 5 grid lies in the fixed slot.
    points: Vec<bool>,
    /// Each point down the content column's centre as its viewport `y`, the unit of the tagged
    /// element there, `None` for none, and whether it lies in a `.wolf-slot`.
    column: Vec<(f64, Option<String>, bool)>,
}

impl EwReading {
    /// Whether the fixed slot's rect is the viewport's, within [`FR_TOLERANCE_PX`].
    fn fixed_covers_viewport(&self) -> bool {
        self.fixed.as_ref().is_some_and(|f| {
            let (left, top, width, height) = f.rect;
            [
                left,
                top,
                width - self.inner_width,
                height - self.inner_height,
            ]
            .iter()
            .all(|d| d.abs() <= FR_TOLERANCE_PX)
        })
    }

    /// Whether a point down the content column with `y` inside `ys` hits a rendered unit, a
    /// tagged element outside every slot.
    fn hits_unit(&self, ys: impl Fn(f64) -> bool) -> bool {
        self.column
            .iter()
            .any(|(y, unit, in_slot)| ys(*y) && unit.is_some() && !in_slot)
    }

    /// The `data-row` of the first of the range's rows whose text holds [`EW_WORD`].
    fn word_row(&self) -> Option<i64> {
        self.range_at
            .iter()
            .find(|(_, _, text)| text.contains(EW_WORD))
            .map(|(row, _, _)| *row)
    }

    /// The `data-row` and viewport top of the first of the range's rows whose text holds
    /// [`EW_WORD`], `None` with no such row or no slot.
    fn word_at(&self) -> Option<(i64, f64)> {
        let (top, _) = self.range?;
        self.range_at
            .iter()
            .find(|(_, _, text)| text.contains(EW_WORD))
            .map(|(row, offset, _)| (*row, top + offset))
    }
}

/// Parses an [`EW_SCRIPT_TEMPLATE`] answer's raw JSON into an [`EwReading`], `None` when it holds
/// no such reading.
fn ew_reading(raw: &str) -> Option<EwReading> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let r = &value["reading"];
    let fixed = &r["fixed"];
    let fixed = if fixed.is_null() {
        None
    } else {
        let rows = fixed["rows"]
            .as_array()?
            .iter()
            .map(|row| Some((row[0].as_f64()?, row[1].as_str()?.to_owned())))
            .collect::<Option<Vec<_>>>()?;
        Some(EwFixed {
            rect: (
                fixed["left"].as_f64()?,
                fixed["top"].as_f64()?,
                fixed["width"].as_f64()?,
                fixed["height"].as_f64()?,
            ),
            in_slot: fixed["inSlot"].as_bool()?,
            rows,
        })
    };
    let range = &r["range"];
    let range = if range.is_null() {
        None
    } else {
        Some((range["top"].as_f64()?, range["bottom"].as_f64()?))
    };
    let hidden = r["hidden"]
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let range_rows = r["rangeRows"]
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let range_at = r["rangeAt"]
        .as_array()?
        .iter()
        .map(|row| {
            Some((
                row[0].as_i64()?,
                row[1].as_f64()?,
                row[2].as_str()?.to_owned(),
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    let points = r["points"]
        .as_array()?
        .iter()
        .map(Value::as_bool)
        .collect::<Option<Vec<_>>>()?;
    let column = r["column"]
        .as_array()?
        .iter()
        .map(|p| {
            Some((
                p[0].as_f64()?,
                p[1].as_str().map(str::to_owned),
                p[2].as_bool()?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(EwReading {
        scroll_y: r["scrollY"].as_f64()?,
        inner_height: r["innerHeight"].as_f64()?,
        inner_width: r["innerWidth"].as_f64()?,
        scroll_height: r["scrollHeight"].as_f64()?,
        cell: r["cell"].as_f64(),
        hidden,
        range,
        cursor: r["cursor"].as_f64(),
        fixed,
        range_rows,
        range_at,
        points,
        column,
    })
}

/// The file `smoke`'s run writes its readings to, under the target directory, since a passing
/// smoke deletes its cage log.
fn ew_readings_path(smoke: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{smoke}_readings.txt"))
}

/// One launch of a whole-window scenario: its smoke's name, its body, each reading's label with
/// the script it runs after its reading, its markers, the variables it exports beyond those
/// [`ew_launch`] sets, and the readbacks beside V that it writes.
struct EwLaunch<'a> {
    smoke: &'a str,
    body: &'a str,
    readings: &'a [(&'a str, String)],
    markers: &'a [&'a str],
    env: &'a [(&'a str, String)],
    readbacks: &'a [&'a PathBuf],
}

/// What [`ew_launch`] leaves: V's window, each reading's raw answer in its label's order, and the
/// cage log.
struct EwRun {
    win: i64,
    raws: Vec<String>,
    log: SlLog,
}

/// Runs `launch`'s body, appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and
/// [`SL_HELPERS`], in a lone pane over [`ew_body`] as [`EW_DOC_FILE`] in a fresh cwd, with
/// `ACTIVE_RANGE_LOG_ENV` and [`SMOKE_PAGE_SCRIPT_ENV`] set. Each reading's
/// [`EW_SCRIPT_TEMPLATE`] script is exported as `EW_<label>`, the markers as `EW_M1` on, and V's
/// file, which the body writes `[win_getid()]` to, as `EW_V`. Panics on a precondition the
/// smokes' docs list, and writes the readings to [`ew_readings_path`] before it returns.
fn ew_launch(launch: &EwLaunch<'_>, runtime_dir: &CageRuntime<'_>) -> EwRun {
    let smoke = launch.smoke;
    let body = ew_body();
    let table: Vec<(u32, u32)> = unit_table(&body)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table,
        ew_units(),
        "{smoke}: premise: {EW_DOC_FILE}'s unit table must be the units the assertions name"
    );
    let cwd = make_temp_cwd();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(smoke, &cwd, &[(EW_DOC_FILE, body.trim_end_matches('\n'))]);
    let out_png = runtime_dir.join("wolf_gnome_ew_unused.png");
    let v_path = runtime_dir.join("wolf_gnome_ew_v.txt");
    clear_evidence(&v_path, smoke);
    for path in launch.readbacks {
        clear_evidence(path, smoke);
    }
    let scripts: Vec<(&str, PathBuf)> = launch
        .readings
        .iter()
        .map(|(label, after)| {
            let path = runtime_dir.join(format!("wolf_gnome_ew_{label}.js"));
            let script = EW_SCRIPT_TEMPLATE
                .replace("@LABEL@", label)
                .replace("@AFTER@", after);
            std::fs::write(&path, script).unwrap_or_else(|e| {
                panic!(
                    "{smoke}: failed to write the script {}: {e}",
                    path.display()
                )
            });
            (*label, path)
        })
        .collect();

    let script = format!(
        "{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{}",
        launch.body
    );
    let mut cmd = pointer_command(&script, &cwd, runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("EW_DOC", EW_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("EW_V", &v_path);
    for (name, value) in launch.env {
        cmd.env(name, value);
    }
    for (label, path) in &scripts {
        cmd.env(format!("EW_{label}"), path);
    }
    for (n, marker) in launch.markers.iter().enumerate() {
        cmd.env(format!("EW_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless whole-window scenario");
    if status.code() != Some(GK_PAGE_SCRIPT_EXIT) {
        assert_pointer_scenario_succeeded(smoke, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let mut files = vec![&v_path];
    files.extend(launch.readbacks.iter().copied());
    let evidence = Evidence {
        smoke,
        status,
        files: &files,
        codes: EW_CODES,
    };
    evidence.require(&files, "V");
    let v = read_readback(&v_path, smoke);
    let Some(win) = v.lines().next().and_then(|w| w.parse::<i64>().ok()) else {
        panic!("{smoke}: precondition: V must hold a window handle; V holds {v:?}");
    };
    let log = SlLog::read(smoke, runtime_dir, launch.markers);
    log.print(smoke);
    let raws: Vec<String> = launch
        .readings
        .iter()
        .map(|(label, _)| {
            let answer = log.answer(smoke, label);
            assert_eq!(
                answer.win, win,
                "{smoke}: precondition: {label} must run in window {win}'s page, V's, in a lone \
                 pane"
            );
            answer.raw.clone()
        })
        .collect();
    let readings_path = ew_readings_path(smoke);
    let written = launch
        .readings
        .iter()
        .zip(&raws)
        .map(|((label, _), raw)| format!("{label} {raw}\n"))
        .collect::<String>();
    std::fs::write(&readings_path, written).unwrap_or_else(|e| {
        panic!(
            "{smoke}: failed to write the readings to {}: {e}",
            readings_path.display()
        )
    });
    EwRun { win, raws, log }
}

/// Parses `run`'s answer to reading `k` of `readings`, panicking as a precondition when it holds
/// no [`EwReading`].
fn ew_parsed(smoke: &str, run: &EwRun, readings: &[(&str, String)], k: usize) -> EwReading {
    ew_reading(&run.raws[k]).unwrap_or_else(|| {
        panic!(
            "{smoke}: precondition: {} must answer its numbers, slots and points; it answered {}",
            readings[k].0, run.raws[k]
        )
    })
}

/// **While a search pattern is typed in an edit pane that edits in place, its page stays rendered
/// and hides the match's unit behind the range's slot, whose rows are Neovim's own from the
/// match's row down, with none above the range and no cursor, each where Neovim's window shows it;
/// `<Esc>` brings the page back to where it stood; and Return lands on the match's unit, rendered
/// around it, and holds the page, with the cursor's row where Neovim's window drew the match
/// (`specs/page-search.md#the-landing-range`,
/// `specs/edit-in-place-page.md#page-rules`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`EW_BODY`] walks [`EW_DOC_FILE`] through its keys, the page
/// answering [`EW_READINGS`] in turn and [`EW_MARKERS`] splitting the cage log. V reads
/// `[win_getid()]`. "The fixed slot" is a reading's `.wolf-slot` whose computed `position` is
/// `fixed`, "the column" its points down the content column's centre, and "the range's rows" its
/// `.wolf-row`s inside the range's slot and outside the fixed slot, each with its `data-row`, the
/// window row it draws.
///
/// ## Assertions
///
/// Preconditions panic first: [`ew_body`]'s unit table is [`ew_units`]; the scenario ran; V names
/// a window; each marker is one whole line of the cage log, in order; every active-range and
/// page-script line parses; and each reading has one answer from V's window, holding its numbers.
///
/// Four premises are collected with the assertions: R0 holds a cell height; R1's word row and the
/// row after it fit the viewport at R0's cell; a row of R3a's range holds [`EW_WORD`], its
/// `data-row` the word row; and R3's scroll lies more than a pixel above
/// `0` and its cursor's top in the document, where a hold of row `0` scrolls to, more than a pixel
/// below `scrollHeight - innerHeight`, so no clamp reaches the hold nor that one. The assertions
/// are each evaluated and collected, and the test fails at the end listing every failed one by its
/// ID. The readings are written to [`ew_readings_path`] before any is judged.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | R0 | R0 has no fixed slot and the column hits a rendered unit | premise |
/// | R1-range | R1 has no fixed slot, hides the `zephyr` unit alone, and the column hits a rendered unit | discriminator |
/// | R1-rows | R1's range has two rows, each at or below its slot's top, the first holding [`EW_WORD`], and no cursor | discriminator |
/// | R1-place | R1's word row stands its `data-row` times R0's cell below the viewport's top, and R1's `scrollY` is whole | discriminator |
/// | R2 | R2's `scrollY` is R0's, it hides `1-2` alone, no fixed slot stands and the column hits a rendered unit | discriminator |
/// | R3-range | R3's slot hides the `zephyr` unit alone and no fixed slot stands | discriminator |
/// | R3-row | R3's cursor stands R3a's word row times R0's cell below the viewport's top | discriminator |
/// | R3-hold | R3's `scrollY` is R3a's | discriminator |
/// | R3-around | the column hits a rendered unit above R3's slot and one below it | discriminator |
#[test]
fn a_search_line_frames_its_match_and_lands_under_cage() {
    const SMOKE: &str = "a_search_line_frames_its_match_and_lands_under_cage";

    let readings: Vec<(&str, String)> = EW_READINGS
        .iter()
        .map(|&label| (label, String::new()))
        .collect();
    let runtime_dir = require_smoke_env();
    let run = ew_launch(
        &EwLaunch {
            smoke: SMOKE,
            body: EW_BODY,
            readings: &readings,
            markers: &EW_MARKERS,
            env: &[("EW_TYPED", EW_TYPED.to_owned())],
            readbacks: &[],
        },
        &runtime_dir,
    );
    let [r0, r1, r2, r3a, r3] = [0, 1, 2, 3, 4].map(|k| ew_parsed(SMOKE, &run, &readings, k));
    eprintln!(
        "{SMOKE} readings: window {}; R0 scrollY {}, innerHeight {}, scrollHeight {}, cell \
         {:?}; R1 hidden {:?}, range rows {:?}; R2 scrollY {}, hidden {:?}; R3a word row {:?}; \
         R3 scrollY {}, cursor {:?}, hidden {:?}; written to {}",
        run.win,
        r0.scroll_y,
        r0.inner_height,
        r0.scroll_height,
        r0.cell,
        r1.hidden,
        r1.range_at,
        r2.scroll_y,
        r2.hidden,
        r3a.word_row(),
        r3.scroll_y,
        r3.cursor,
        r3.hidden,
        ew_readings_path(SMOKE).display()
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let zephyr = ew_zephyr_unit();

    pt_check(
        &mut failures,
        "R0",
        r0.fixed.is_none() && r0.cell.is_some() && r0.hits_unit(|_| true),
        || {
            format!(
                "premise: R0, before any search, must stand with no fixed slot, a cell height and \
                 a rendered unit down the content column; its fixed slot is {:?}, its cell {:?} \
                 and its column {:?}, each as (y, unit, in a slot)",
                r0.fixed, r0.cell, r0.column
            )
        },
    );

    pt_check(
        &mut failures,
        "R1-range",
        r1.fixed.is_none() && r1.hidden == [zephyr.as_str()] && r1.hits_unit(|_| true),
        || {
            format!(
                "after /{EW_TYPED}, R1 must have no fixed slot and hide {zephyr}, the match's unit, \
                 alone, with a rendered unit down the content column; its fixed slot is {:?}, it \
                 hides {:?} and its column is {:?}, each as (y, unit, in a slot). A fixed slot is \
                 the window shown whole; 1-2 hidden a range that stayed where the line opened",
                r1.fixed, r1.hidden, r1.column
            )
        },
    );

    let first_word = r1
        .range_at
        .first()
        .is_some_and(|(_, _, text)| text.contains(EW_WORD));
    pt_check(
        &mut failures,
        "R1-rows",
        r1.range_at.len() == 2
            && r1
                .range_at
                .iter()
                .all(|(_, offset, _)| *offset >= -FR_TOLERANCE_PX)
            && first_word
            && r1.cursor.is_none(),
        || {
            format!(
                "after /{EW_TYPED}, R1's range must hold two rows, each at or below its slot's top \
                 within {FR_TOLERANCE_PX}px, the first holding {EW_WORD:?}, and no cursor; its \
                 rows are {:?}, each as (data-row, top less the slot's top, text), and its cursor \
                 {:?}, None for none. A row above the slot's top is a row drawn above the range",
                r1.range_at, r1.cursor
            )
        },
    );

    let placed = r1.word_at();
    let fits = placed
        .zip(r0.cell)
        .is_some_and(|((row, _), cell)| (row + 1) as f64 * cell <= r1.inner_height);
    pt_check(&mut failures, "premise", fits, || {
        format!(
            "premise: after /{EW_TYPED}, a row of R1's range must hold {EW_WORD:?}, and it and \
                 the row after it must fit R1's innerHeight {} at R0's cell {:?}, so Neovim's \
                 placement shows it; its (data-row, viewport top) is {placed:?}",
            r1.inner_height, r0.cell
        )
    });
    let place = placed
        .zip(r0.cell)
        .map(|((row, top), cell)| (top, row as f64 * cell));
    pt_check(
        &mut failures,
        "R1-place",
        place.is_some_and(|(top, want)| (top - want).abs() <= EW_ROUND_PX + FR_TOLERANCE_PX)
            && r1.scroll_y == r1.scroll_y.round(),
        || {
            format!(
                "after /{EW_TYPED}, R1's row holding {EW_WORD:?} must stand its data-row times \
                 R0's cell {:?} below the viewport's top, where Neovim's window shows it, within \
                 {EW_ROUND_PX}px and {FR_TOLERANCE_PX}px, at a whole scrollY; its (viewport top, \
                 wanted top) is {place:?}, None for no such row or cell, and R1's scrollY {}. A \
                 row far below the viewport is a page that stayed where the line opened",
                r0.cell, r1.scroll_y
            )
        },
    );

    pt_check(
        &mut failures,
        "R2",
        near(r2.scroll_y, r0.scroll_y)
            && r2.hidden == ["1-2"]
            && r2.fixed.is_none()
            && r2.hits_unit(|_| true),
        || {
            format!(
                "after /{EW_TYPED} and Escape, R2's scrollY must be R0's {}, it must hide 1-2, the \
                 unit the line opened from, alone, no fixed slot must stand and a rendered unit \
                 must show down the content column; R2's scrollY is {}, it hides {:?}, its fixed \
                 slot is {:?} and its column {:?}",
                r0.scroll_y, r2.scroll_y, r2.hidden, r2.fixed, r2.column
            )
        },
    );

    let room = r3.scroll_height - r3.inner_height;
    let row_zero = r3.cursor.map(|cursor| r3.scroll_y + cursor);
    pt_check(
        &mut failures,
        "premise",
        r3.scroll_y > 1.0 && row_zero.is_some_and(|top| top < room - 1.0),
        || {
            format!(
                "premise: R3's scrollY {} must lie more than a pixel above 0, and its cursor's \
                 top in the document, {row_zero:?}, where a hold of row 0 scrolls to, more than a \
                 pixel below the scrollHeight {} less the innerHeight {}, so no clamp reaches the \
                 hold nor that one",
                r3.scroll_y, r3.scroll_height, r3.inner_height
            )
        },
    );

    pt_check(
        &mut failures,
        "R3-range",
        r3.hidden == [zephyr.as_str()] && r3.fixed.is_none() && r3.range.is_some(),
        || {
            format!(
                "after /{EW_TYPED} and Return, R3's slot must hide {zephyr}, the match's unit, \
                 alone, with no fixed slot standing; R3 hides {:?}, its slot is {:?} as (viewport \
                 top, bottom) and its fixed slot {:?}",
                r3.hidden, r3.range, r3.fixed
            )
        },
    );

    let row = r3a.word_row();
    pt_check(&mut failures, "premise", row.is_some(), || {
        format!(
            "premise: after /{EW_TYPED} again, a row of R3a's range must hold {EW_WORD:?}, its \
             data-row the window row Neovim drew it on; its rows are {:?}, each as (data-row, top \
             less the slot's top, text)",
            r3a.range_at
        )
    });
    let want = row.zip(r0.cell).map(|(row, cell)| row as f64 * cell);
    pt_check(
        &mut failures,
        "R3-row",
        matches!((want, r3.cursor), (Some(w), Some(c)) if (w - c).abs() <= EW_ROUND_PX + FR_TOLERANCE_PX),
        || {
            format!(
                "after /{EW_TYPED} and Return, R3's cursor must stand R3a's word row {row:?} times \
                 R0's cell {:?}, {want:?}px, below the viewport's top, within {EW_ROUND_PX}px and \
                 {FR_TOLERANCE_PX}px; it stands at {:?}, None for no cursor. A cursor at the \
                 viewport's top is a hold that took row 0",
                r0.cell, r3.cursor
            )
        },
    );

    pt_check(
        &mut failures,
        "R3-hold",
        near(r3.scroll_y, r3a.scroll_y),
        || {
            format!(
                "after /{EW_TYPED} and Return, R3's scrollY must be R3a's {}, within \
                 {FR_TOLERANCE_PX}px, since the cursor's row shows there; it is {}. Another \
                 scrollY is a landing that scrolled",
                r3a.scroll_y, r3.scroll_y
            )
        },
    );

    let around = r3
        .range
        .is_some_and(|(top, bottom)| r3.hits_unit(|y| y < top) && r3.hits_unit(|y| y > bottom));
    pt_check(&mut failures, "R3-around", around, || {
        format!(
            "after /{EW_TYPED} and Return, the content column must hit a rendered unit above R3's \
             slot {:?} and one below it; its points are {:?}, each as (y, unit, in a slot)",
            r3.range, r3.column
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        run.log.fr.path.display(),
        failures.join("\n")
    );
}

/// What EW2 types over the document: a substitute of [`EW_WORD`] on every line.
const EW2_OVER: &str = ":%s/zephyr/QUUX";

/// What EW2 types on the cursor's line, line 1.
const EW2_ON_LINE: &str = ":s/Paragraph/QUUX";

/// The replacement both of EW2's substitutes type, which no line of [`ew_body`] holds.
const EW2_REPLACEMENT: &str = "QUUX";

/// The readings [`EW2_BODY`] has the page answer, in order.
const EW2_READINGS: [&str; 4] = ["C0", "C1", "C2", "C3"];

/// The markers [`EW2_BODY`] writes to stderr, in order; each splits the cage log.
const EW2_MARKERS: [&str; 4] = [
    "EW2_M1_ARRIVED",
    "EW2_M2_TYPED_OVER",
    "EW2_M3_ESCAPED",
    "EW2_M4_TYPED_ON_LINE",
];

/// Body of [`a_colon_line_turns_the_window_whole_or_previews_in_place_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// Open [`EW_DOC_FILE`] on line 1 and toggle it in place; have Neovim write V; C0, M1. Type
/// [`EW2_OVER`]; C1, M2. Escape; C2, then have Neovim write B; M3. Type [`EW2_ON_LINE`]; C3, M4.
/// Escape and quit. Each step follows a settle.
///
/// It adds no exit code to [`EW_BODY`]'s.
const EW2_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome whole-window smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $EW_DOC"
nvim_ex "WolfToggleEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call writefile([win_getid()], '$EW_V')"
sleep "$MOVE_SETTLE"
page_script "$EW_C0"
echo "$EW_M1" >&2

wtype -- "$EW_OVER"
sleep "$FR_PAGE_SETTLE"
page_script "$EW_C1"
echo "$EW_M2" >&2

wtype -k Escape
sleep "$FR_PAGE_SETTLE"
page_script "$EW_C2"
nvim_ex "call writefile([getline($EW_LINE), &modified], '$EW_B')"
echo "$EW_M3" >&2

wtype -- "$EW_ON_LINE"
sleep "$FR_PAGE_SETTLE"
page_script "$EW_C3"
echo "$EW_M4" >&2

wtype -k Escape
sleep "$MOVE_SETTLE"
hsend quit
exit 0
"#;

/// **A `:` line whose range reaches past the active range shows the window whole while it is
/// typed, with Neovim's preview in a row, and `<Esc>` brings the page back to where it stood with
/// the buffer unchanged; a substitute on the cursor's line leaves the page rendered around the
/// range's slot, whose rows show the preview (`specs/page-search.md#a-colon-line`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`EW2_BODY`] walks [`EW_DOC_FILE`] through its keys, the page
/// answering [`EW2_READINGS`] in turn and [`EW2_MARKERS`] splitting the cage log. V reads
/// `[win_getid()]`, and B `[getline(89), &modified]` after the first `<Esc>`, line 89 being the
/// line of [`EW_ZEPHYR_PARAGRAPH`]. "The fixed slot", "the column" and "the range's rows" are as
/// [`a_search_line_frames_its_match_and_lands_under_cage`] reads them, and "the grid" a reading's
/// 5 by 5 viewport points.
///
/// ## Assertions
///
/// Preconditions panic first: [`ew_body`]'s unit table is [`ew_units`]; the scenario ran; V names
/// a window and B exists; each marker is one whole line of the cage log, in order; every
/// active-range and page-script line parses; and each reading has one answer from V's window,
/// holding its numbers. The assertions are each evaluated and collected, and the test fails at
/// the end listing every failed one by its ID. The readings are written to [`ew_readings_path`]
/// before any is judged.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | C0 | C0 has no fixed slot, a cell height, and the column hits a rendered unit | premise |
/// | C1-whole | every point of C1's grid lies in its fixed slot, the viewport's rect, whose parent is a slot | discriminator |
/// | C1-row | a row of C1's fixed slot holds [`EW2_REPLACEMENT`] | discriminator |
/// | C2 | C2's `scrollY` is C0's, no fixed slot stands and the column hits a rendered unit | discriminator |
/// | C2-buffer | B's line holds [`EW_WORD`] and `&modified` reads `0` | discriminator |
/// | C3-around | C3 has no fixed slot, hides `1-2` alone, and the column hits a rendered unit below its slot | discriminator |
/// | C3-row | a row of C3's range holds [`EW2_REPLACEMENT`] | discriminator |
#[test]
fn a_colon_line_turns_the_window_whole_or_previews_in_place_under_cage() {
    const SMOKE: &str = "a_colon_line_turns_the_window_whole_or_previews_in_place_under_cage";

    let readings: Vec<(&str, String)> = EW2_READINGS
        .iter()
        .map(|&label| (label, String::new()))
        .collect();
    let runtime_dir = require_smoke_env();
    let b_path = runtime_dir.join("wolf_gnome_ew2_b.txt");
    let zephyr_line = 2 * EW_ZEPHYR_PARAGRAPH - 1;
    let run = ew_launch(
        &EwLaunch {
            smoke: SMOKE,
            body: EW2_BODY,
            readings: &readings,
            markers: &EW2_MARKERS,
            env: &[
                ("EW_OVER", EW2_OVER.to_owned()),
                ("EW_ON_LINE", EW2_ON_LINE.to_owned()),
                ("EW_LINE", zephyr_line.to_string()),
                ("EW_B", b_path.display().to_string()),
            ],
            readbacks: &[&b_path],
        },
        &runtime_dir,
    );
    let b = read_readback(&b_path, SMOKE);
    let b: Vec<&str> = b.lines().collect();
    let [c0, c1, c2, c3] = [0, 1, 2, 3].map(|k| ew_parsed(SMOKE, &run, &readings, k));
    let replaced = |rows: &[String]| rows.iter().position(|text| text.contains(EW2_REPLACEMENT));
    let c1_row = c1.fixed.as_ref().and_then(|f| {
        let texts: Vec<String> = f.rows.iter().map(|(_, text)| text.clone()).collect();
        replaced(&texts)
    });
    eprintln!(
        "{SMOKE} readings: window {}; C0 scrollY {}, cell {:?}, hidden {:?}; C1 points covered \
         {}, replaced row {c1_row:?}; C2 scrollY {}; B {b:?}; C3 hidden {:?}, range rows {:?}; \
         written to {}",
        run.win,
        c0.scroll_y,
        c0.cell,
        c0.hidden,
        c1.points.iter().filter(|&&p| p).count(),
        c2.scroll_y,
        c3.hidden,
        c3.range_rows,
        ew_readings_path(SMOKE).display()
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    pt_check(
        &mut failures,
        "C0",
        c0.fixed.is_none() && c0.cell.is_some() && c0.hits_unit(|_| true),
        || {
            format!(
                "premise: C0, before any command line, must stand with no fixed slot, a cell \
                 height and a rendered unit down the content column; its fixed slot is {:?}, its \
                 cell {:?} and its column {:?}, each as (y, unit, in a slot)",
                c0.fixed, c0.cell, c0.column
            )
        },
    );

    let covered = c1.points.iter().filter(|&&p| p).count();
    pt_check(
        &mut failures,
        "C1-whole",
        c1.points.len() == 25
            && covered == 25
            && c1.fixed_covers_viewport()
            && c1.fixed.as_ref().is_some_and(|f| f.in_slot),
        || {
            format!(
                "while {EW2_OVER} is typed, every one of C1's 25 grid points must lie in a fixed \
                 slot whose rect is the {}x{} viewport's and whose parent lies in the range's \
                 slot; {covered} of {} do, and the fixed slot is {:?}, its rect as (left, top, \
                 width, height). None is a page still showing its rendered units",
                c1.inner_width,
                c1.inner_height,
                c1.points.len(),
                c1.fixed
            )
        },
    );

    pt_check(&mut failures, "C1-row", c1_row.is_some(), || {
        format!(
            "while {EW2_OVER} is typed, a row of C1's fixed slot must hold {EW2_REPLACEMENT:?}, \
             Neovim's preview of line {zephyr_line}; its rows are {:?}, each as (viewport top, \
             text)",
            c1.fixed.as_ref().map(|f| &f.rows)
        )
    });

    pt_check(
        &mut failures,
        "C2",
        near(c2.scroll_y, c0.scroll_y) && c2.fixed.is_none() && c2.hits_unit(|_| true),
        || {
            format!(
                "after {EW2_OVER} and Escape, C2's scrollY must be C0's {}, no fixed slot must \
                 stand and a rendered unit must show down the content column; C2's scrollY is \
                 {}, its fixed slot {:?} and its column {:?}",
                c0.scroll_y, c2.scroll_y, c2.fixed, c2.column
            )
        },
    );

    pt_check(
        &mut failures,
        "C2-buffer",
        b.len() == 2 && b[0].contains(EW_WORD) && b[1] == "0",
        || {
            format!(
                "after {EW2_OVER} and Escape, B must read line {zephyr_line} holding {EW_WORD:?} \
                 and &modified 0, the buffer as the line found it; B reads {b:?}. A line holding \
                 {EW2_REPLACEMENT:?} or a 1 is a substitute that ran"
            )
        },
    );

    let below = c3
        .range
        .is_some_and(|(_, bottom)| c3.hits_unit(|y| y > bottom));
    pt_check(
        &mut failures,
        "C3-around",
        c3.fixed.is_none() && c3.hidden == ["1-2"] && below,
        || {
            format!(
                "while {EW2_ON_LINE} is typed on line 1, C3 must have no fixed slot, hide 1-2, \
                 the cursor's unit, alone, and the content column must hit a rendered unit below \
                 its slot {:?}; its fixed slot is {:?}, it hides {:?} and its column is {:?}, \
                 each as (y, unit, in a slot)",
                c3.range, c3.fixed, c3.hidden, c3.column
            )
        },
    );

    pt_check(
        &mut failures,
        "C3-row",
        replaced(&c3.range_rows).is_some(),
        || {
            format!(
                "while {EW2_ON_LINE} is typed on line 1, a row of C3's range must hold \
                 {EW2_REPLACEMENT:?}, Neovim's preview of the cursor's line; its rows read {:?}",
                c3.range_rows
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        run.log.fr.path.display(),
        failures.join("\n")
    );
}

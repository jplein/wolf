//! The preview pager smokes: keys typed in a preview pane scroll its page as a pager's do, and a
//! wheel that takes the scratch cursor's place out of view moves that cursor onto the first
//! block in view (`specs/preview-navigation.md#the-keys`,
//! `specs/preview-navigation.md#the-cursor-and-the-page`, `specs/preview-navigation.md#the-view`).
//!
//! Each smoke previews [`PG_DOC_FILE`], 120 one-line paragraphs, in the lone pane with
//! `:WolfPreview`, so paragraph `k` is source lines `2k − 1` to `2k`, the unit
//! `[data-wolf-unit^="2k−1-"]`, and line `k` of the scratch. It reads the page through the
//! test-only [`SMOKE_PAGE_SCRIPT_ACTION`], as `edit_in_place_view.rs` does, with scripts that
//! [`pg_script`] builds: each answers a reading, [`PgReading`], of `scrollY`, `innerHeight`,
//! `scrollHeight`, the cell, the `--wolf-baseline` the page logic takes it from, each
//! paragraph's place, the box of its first character in the document's coordinates, and the
//! targets of the page logic's `scrollTo` calls since a script wrapped it. The scripts run in the
//! page's default world, where the page logic runs. `n` is `max(1, floor(innerHeight / cell))`,
//! and every expected scroll is worked out from a reading by the spec's rules.
//!
//! With `page_presentation::ACTIVE_RANGE_LOG_ENV` set, the app writes a [`PG_PAGER_PREFIX`] line
//! with the window's cursor each time it hands a preview's page a pager presentation, which
//! the smokes read for the cursor. Nothing is captured or OCRed.
//!
//! ## Premises about the components
//!
//! - Under `cage`, WebKitGTK fires the page's `scroll` event after a `window.scrollTo`, as
//!   `edit_in_place_view.rs` measures, so a scroll the page makes reaches the pane's scroll
//!   report with no event of the smoke's.
//! - A wheel detent over the page scrolls it by tens of pixels, as `edit_in_place_page.rs`
//!   measures, so [`PW_WHEEL_DETENTS`] detents take the first line's place, under one cell from
//!   the page's top, out of view; PN41's premise rows check it on every run.
//! - Under `cage`, WebKitGTK scrolls the page for a wheel over several frames, and the pane asks
//!   the page's view at the scroll reports they bring. So one wheel can bring several views, and
//!   the cursor can move at each, as
//!   `notes/preview-navigation-measurements-scroll.md#a-wheels-scroll` records.

use super::edit_in_place_frames::{near, FR_PAGE_SETTLE};
use super::edit_in_place_view::SL_SCRIPT_PREFIX;
use super::extras::EXTRAS_HELPERS;
use super::pointer::SCROLL_AXIS_VALUE;
use super::preview_appearance::preview_theme_pane_area;
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

use serde_json::Value;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::page_presentation::ACTIVE_RANGE_LOG_ENV;

/// The Markdown buffer the smokes here preview. Its name carries no asserted term.
pub(crate) const PG_DOC_FILE: &str = "pgdoc.md";

/// How many paragraphs [`pg_body`] writes.
pub(crate) const PG_PARAGRAPHS: usize = 120;

/// The start of the line the app writes for each pager presentation it hands a page:
/// `page_presentation::PAGER_LOG_PREFIX`, re-typed so the binary builds without it.
pub(crate) const PG_PAGER_PREFIX: &str = "wolf-pager:";

/// The text of [`PG_DOC_FILE`]: [`PG_PARAGRAPHS`] one-line paragraphs, each followed by a blank
/// line, and no other block.
pub(crate) fn pg_body() -> String {
    (1..=PG_PARAGRAPHS)
        .map(|k| format!("Paragraph {k} is one line of the pager document.\n\n"))
        .collect()
}

/// Writes [`pg_body`] into `cwd` as [`PG_DOC_FILE`].
pub(crate) fn write_pg_doc(smoke: &str, cwd: &Path) {
    let body = pg_body();
    // The writer ends the file in a newline of its own, so the body gives it one fewer.
    let body = body.strip_suffix('\n').unwrap_or(&body);
    write_relaunch_fixtures(smoke, cwd, &[(PG_DOC_FILE, body)]);
}

/// The page script every reading runs, before `@LABEL@`, `@COUNT@`, `@BEFORE@` and `@AFTER@` are
/// filled in: `@BEFORE@` runs before the reading and `@AFTER@` after it, with the reading as
/// `reading`, and the script answers the reading as one JSON string.
const PG_SCRIPT_TEMPLATE: &str = r#"(function () {
  @BEFORE@
  var cell = parseFloat(getComputedStyle(document.body).getPropertyValue('--wolf-baseline'));
  var boxes = [];
  for (var k = 1; k <= @COUNT@; k++) {
    var e = document.querySelector('[data-wolf-unit^="' + (2 * k - 1) + '-"]');
    var t = e ? document.createTreeWalker(e, NodeFilter.SHOW_TEXT).nextNode() : null;
    if (!t) { boxes.push(null); continue; }
    var r = document.createRange();
    r.setStart(t, 0);
    r.setEnd(t, 1);
    var b = r.getBoundingClientRect();
    boxes.push([b.top + window.scrollY, b.bottom + window.scrollY]);
  }
  var reading = {
    label: '@LABEL@',
    scrollY: window.scrollY,
    inner: window.innerHeight,
    scrollHeight: document.documentElement.scrollHeight,
    cell: cell,
    boxes: boxes,
    calls: window.__wolfTestScrolls || null
  };
  @AFTER@
  return JSON.stringify(reading);
})()"#;

/// What a reading's script does after it reads: wraps `window.scrollTo`, keeping the original,
/// and starts the record of the page logic's calls afresh.
pub(crate) const PG_WRAP: &str = r#"if (!window.__wolfTestScrollTo) {
    window.__wolfTestScrollTo = window.scrollTo.bind(window);
    window.scrollTo = function (x, y) {
      window.__wolfTestScrolls.push(typeof x === 'object' && x ? x.top : y);
      return window.__wolfTestScrollTo(x, y);
    };
  }
  window.__wolfTestScrolls = [];"#;

/// What PN40's first reading does after it reads: names, as `near`, the paragraph furthest
/// below the viewport whose place's bottom lies at most `ceil(n / 2)` cells below it, and as
/// `far` the next one.
const PG_NEAR_FAR: &str = r#"var n = Math.max(1, Math.floor(reading.inner / cell));
  var view = reading.scrollY + reading.inner;
  var nearest = null;
  for (var k = 1; k <= boxes.length; k++) {
    var d = boxes[k - 1] ? Math.ceil((boxes[k - 1][1] - view) / cell) : 0;
    if (d > 0 && d <= Math.ceil(n / 2)) { nearest = k; }
  }
  reading.near = nearest;
  reading.far = nearest === null ? null : nearest + 1;"#;

/// The page script for the reading `label`, with `before` and `after` run around it.
pub(crate) fn pg_script(label: &str, before: &str, after: &str) -> String {
    PG_SCRIPT_TEMPLATE
        .replace("@BEFORE@", before)
        .replace("@AFTER@", after)
        .replace("@COUNT@", &PG_PARAGRAPHS.to_string())
        .replace("@LABEL@", label)
}

/// Writes `script` into `runtime_dir` as the script of reading `label` of `smoke`, under
/// `prefix`, and returns its path.
pub(crate) fn write_pg_script(
    smoke: &str,
    runtime_dir: &Path,
    prefix: &str,
    label: &str,
    script: &str,
) -> PathBuf {
    let path = runtime_dir.join(format!("{prefix}_{label}.js"));
    std::fs::write(&path, script).unwrap_or_else(|e| {
        panic!(
            "{smoke}: failed to write the script {}: {e}",
            path.display()
        )
    });
    path
}

/// One reading a page script answered, as the module's doc describes it.
#[derive(Debug)]
pub(crate) struct PgReading {
    /// The script's label.
    pub(crate) label: String,
    /// `scrollY`.
    pub(crate) scroll_y: f64,
    /// `innerHeight`.
    pub(crate) inner: f64,
    /// `document.documentElement.scrollHeight`.
    pub(crate) scroll_height: f64,
    /// The page's `--wolf-baseline`, the cell.
    pub(crate) cell: f64,
    /// Paragraph `k`'s place, `boxes[k − 1]`, as its top and bottom in the document's
    /// coordinates, `None` for a paragraph the page shows no text of.
    pub(crate) boxes: Vec<Option<(f64, f64)>>,
    /// The targets of the page logic's `scrollTo` calls since a script wrapped it, `None` while
    /// none has.
    pub(crate) calls: Option<Vec<f64>>,
    /// The `near` a script named, PN40's first reading's alone.
    pub(crate) near: Option<usize>,
    /// The `far` a script named.
    pub(crate) far: Option<usize>,
}

impl PgReading {
    /// Parses a script's answer, `None` for anything that is no reading.
    fn parse(value: &Value) -> Option<Self> {
        let number = |key: &str| value[key].as_f64();
        let boxes = value["boxes"]
            .as_array()?
            .iter()
            .map(|b| Some((b[0].as_f64()?, b[1].as_f64()?)))
            .collect();
        let calls = value["calls"]
            .as_array()
            .map(|calls| calls.iter().filter_map(Value::as_f64).collect());
        let index = |key: &str| value[key].as_u64().and_then(|k| usize::try_from(k).ok());
        Some(Self {
            label: value["label"].as_str()?.to_owned(),
            scroll_y: number("scrollY")?,
            inner: number("inner")?,
            scroll_height: number("scrollHeight")?,
            cell: number("cell")?,
            boxes,
            calls,
            near: index("near"),
            far: index("far"),
        })
    }

    /// Paragraph `k`'s place, `None` for none.
    pub(crate) fn place(&self, k: usize) -> Option<(f64, f64)> {
        k.checked_sub(1)
            .and_then(|i| self.boxes.get(i).copied().flatten())
    }

    /// Whether every paragraph has a place.
    pub(crate) fn shows_every_paragraph(&self) -> bool {
        self.boxes.len() == PG_PARAGRAPHS && self.boxes.iter().all(Option::is_some)
    }

    /// The viewport's whole cells, `n`.
    pub(crate) fn cells(&self) -> f64 {
        (self.inner / self.cell).floor().max(1.0)
    }

    /// The furthest the page scrolls.
    pub(crate) fn scroll_max(&self) -> f64 {
        (self.scroll_height - self.inner).max(0.0)
    }

    /// `y` clamped to the scrolls the page can make.
    pub(crate) fn clamp(&self, y: f64) -> f64 {
        y.max(0.0).min(self.scroll_max())
    }

    /// The scroll that puts paragraph `k`'s place in the viewport's middle, clamped.
    fn centred(&self, k: usize) -> Option<f64> {
        self.place(k)
            .map(|(top, bottom)| self.clamp(((top + bottom - self.inner) / 2.0).round()))
    }

    /// The first paragraph whose place lies wholly inside the viewport, `None` for none.
    pub(crate) fn first_in_view(&self) -> Option<usize> {
        (1..=self.boxes.len()).find(|&k| {
            self.place(k).is_some_and(|(top, bottom)| {
                top >= self.scroll_y && bottom <= self.scroll_y + self.inner
            })
        })
    }

    /// The reading without its boxes, for a failure message.
    pub(crate) fn summary(&self) -> String {
        format!(
            "{} {{scrollY {}, innerHeight {}, scrollHeight {}, cell {}, n {}, {} places, calls \
             {:?}}}",
            self.label,
            self.scroll_y,
            self.inner,
            self.scroll_height,
            self.cell,
            self.cells(),
            self.boxes.iter().flatten().count(),
            self.calls
        )
    }
}

/// A smoke's cage log: the page-script answers, the pager lines and the markers it holds.
pub(crate) struct PgLog {
    /// Every page-script answer, with its window.
    answers: Vec<(i64, PgReading)>,
    /// Each pager line's window and cursor line, with how many markers come before it.
    pager: Vec<(usize, i64, u32)>,
    /// How many of the markers the log holds, in order.
    seen: usize,
}

impl PgLog {
    /// Reads `smoke`'s cage log in `runtime_dir`, split at `markers`. Panics as a precondition
    /// unless every page-script and pager line parses.
    pub(crate) fn read(smoke: &str, runtime_dir: &Path, markers: &[&str]) -> Self {
        let path = runtime_dir.join(CAGE_LOG_NAME);
        let log = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "{smoke}: could not read the cage log {}: {e}",
                path.display()
            )
        });
        let mut answers = Vec::new();
        let mut pager = Vec::new();
        let mut seen = 0;
        for line in log.lines() {
            if seen < markers.len() && line == markers[seen] {
                seen += 1;
            } else if let Some(body) = line.strip_prefix(SL_SCRIPT_PREFIX) {
                answers.push(parse_pg_answer(body).unwrap_or_else(|why| {
                    panic!("{smoke}: the page-script line {line:?} does not parse: {why}")
                }));
            } else if let Some(body) = line.strip_prefix(PG_PAGER_PREFIX) {
                let field = |name: &str| {
                    body.split_whitespace()
                        .find_map(|field| field.strip_prefix(name))
                        .and_then(|value| value.parse::<i64>().ok())
                };
                let (Some(win), Some(at)) = (field("win="), field("line=")) else {
                    panic!("{smoke}: the pager line {line:?} names no `win=` or no `line=`")
                };
                let at = u32::try_from(at).unwrap_or_else(|_| {
                    panic!("{smoke}: the pager line {line:?}'s line is no line")
                });
                pager.push((seen, win, at));
            }
        }
        Self {
            answers,
            pager,
            seen,
        }
    }

    /// Panics as a precondition of `smoke` unless the log holds each of `markers` as a whole
    /// line, in order.
    pub(crate) fn require_markers(&self, smoke: &str, markers: &[&str]) {
        assert_eq!(
            self.seen,
            markers.len(),
            "{smoke}: precondition: the cage log must hold each of the markers {markers:?} as a \
             whole line, in order; it holds the first {}",
            self.seen
        );
    }

    /// The reading labelled `label`, `None` when there is none.
    pub(crate) fn reading(&self, label: &str) -> Option<&PgReading> {
        self.answers
            .iter()
            .find(|(_, reading)| reading.label == label)
            .map(|(_, reading)| reading)
    }

    /// The window whose page answered the reading labelled `label`.
    pub(crate) fn win(&self, label: &str) -> Option<i64> {
        self.answers
            .iter()
            .find(|(_, reading)| reading.label == label)
            .map(|&(win, _)| win)
    }

    /// The cursor lines of window `win`'s pager lines after marker `after`, or the log's start
    /// for `0`, and before marker `before`.
    pub(crate) fn lines_between(&self, win: i64, after: usize, before: usize) -> Vec<u32> {
        self.pager
            .iter()
            .filter(|&&(seen, w, _)| w == win && seen >= after && seen < before)
            .map(|&(_, _, line)| line)
            .collect()
    }

    /// The cursor line of window `win`'s last pager line before marker `before`.
    pub(crate) fn line_before(&self, win: i64, before: usize) -> Option<u32> {
        self.lines_between(win, 0, before).last().copied()
    }

    /// Prints every answer and pager line on `<smoke> readings:` lines.
    pub(crate) fn print(&self, smoke: &str) {
        for (win, reading) in &self.answers {
            eprintln!("{smoke} readings: window {win}: {}", reading.summary());
        }
        for (seen, win, line) in &self.pager {
            eprintln!(
                "{smoke} readings: a pager line of window {win} after marker {seen}: line {line}"
            );
        }
    }
}

/// Parses what follows [`SL_SCRIPT_PREFIX`] on a page-script line: `win=<win> answer=<JSON>`.
fn parse_pg_answer(body: &str) -> Result<(i64, PgReading), String> {
    let (head, raw) = body.split_once(" answer=").ok_or_else(|| {
        "it has no ` answer=` field: the script failed or found no page".to_owned()
    })?;
    let win = head
        .strip_prefix("win=")
        .ok_or_else(|| format!("{head:?} has no `win=` field"))?
        .parse()
        .map_err(|e| format!("its `win=` is no window handle: {e}"))?;
    let value: Value = serde_json::from_str(raw).map_err(|e| format!("its answer: {e}"))?;
    let reading = PgReading::parse(&value).ok_or_else(|| "its answer is no reading".to_owned())?;
    Ok((win, reading))
}

/// Shell helpers the bodies here use, after [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// `pg_read <file> <code>` activates [`SMOKE_PAGE_SCRIPT_ACTION`] with `<file>` over the app's
/// bus, and exits with `<code>` unless `gdbus` exits 0 and the cage log gains one more
/// [`SL_SCRIPT_PREFIX`] line within `FILE_TRIES` polls; it then settles. `pg_click` clicks the
/// page's middle, parking the pointer first so the motion delivers a real enter.
pub(crate) const PG_HELPERS: &str = r#"
# A key's way to Neovim, its report, core's presentation and the page's scroll.
KEY_SETTLE=1.5

pg_lines() {
    grep -cF -- "$PG_PREFIX" "$PG_LOG" || true
}

pg_read() {
    _pg_before=$(pg_lines)
    _pg_rc=0
    gdbus call --session --dest "$PG_APP_ID" --object-path "$PG_APP_PATH" \
        --method org.gtk.Actions.Activate "$PG_ACTION" "[<'$1'>]" "{}" >/dev/null || _pg_rc=$?
    if [ "$_pg_rc" -ne 0 ]; then
        echo "wolf-gnome pager smoke: gdbus Activate $PG_ACTION $1 exited $_pg_rc, not 0." >&2
        exit "$2"
    fi
    _pg_n=0
    while [ "$(pg_lines)" -le "$_pg_before" ]; do
        _pg_n=$((_pg_n + 1))
        if [ "$_pg_n" -ge "$FILE_TRIES" ]; then
            echo "wolf-gnome pager smoke: the app logged no answer to $1." >&2
            exit "$2"
        fi
        sleep "$WAIT_INTERVAL"
    done
    sleep "$SETTLE"
}

pg_click() {
    hsend motion 1 1
    sleep "$SETTLE"
    hsend motion "$PG_PAGE_X" "$PG_PAGE_Y"
    hsend press "$BTN_LEFT"
    hsend release "$BTN_LEFT"
    sleep "$SETTLE"
}
"#;

/// The environment [`PG_HELPERS`] reads, for `smoke`'s command: the app's bus names, the
/// action, the log and its prefix, and the page's middle, where `pg_click` clicks.
pub(crate) fn pg_env(cmd: &mut Command, runtime_dir: &Path) {
    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    let page_x = pixel_target(area_x + area_w / 2.0, "the page's middle column");
    let page_y = pixel_target(area_y + area_h / 2.0, "the page's middle row");
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("PG_APP_ID", TM_APP_ID)
        .env("PG_APP_PATH", TM_APP_PATH)
        .env("PG_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("PG_PREFIX", SL_SCRIPT_PREFIX)
        .env("PG_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("PG_DOC", PG_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("PG_PAGE_X", page_x.to_string())
        .env("PG_PAGE_Y", page_y.to_string());
}

/// Ends `smoke`'s run when its scenario exited non-zero: with `codes`' meaning for a code of
/// `band`, and through [`assert_pointer_scenario_succeeded`] for any other.
pub(crate) fn pg_require_success(
    smoke: &str,
    status: ExitStatus,
    band: &std::ops::RangeInclusive<i32>,
    codes: &str,
    cwd: &Path,
    out_png: &Path,
) {
    match status.code() {
        Some(code) if band.contains(&code) => {
            panic!("{smoke}: the scenario exited {code}, a code of its own band. {codes}")
        }
        _ => assert_pointer_scenario_succeeded(smoke, status, cwd, out_png),
    }
}

// --- PN40: the keys ----------------------------------------------------------------------------

/// The readings [`PG_BODY`] has the page answer, in order, with the keys typed before each,
/// `None` for the first.
const PG_READINGS: [(&str, Option<&str>); 14] = [
    ("R0", None),
    ("R1", Some("j")),
    ("R2", Some("k")),
    ("R3", Some("5j")),
    ("R4", Some("<C-d>")),
    ("R5", Some("<C-f>")),
    ("R6", Some("G")),
    ("R7", Some("gg")),
    ("R8", Some("{near}G")),
    ("R9", Some("gg")),
    ("R10", Some("{far}G")),
    ("R11", Some("zt")),
    ("R12", Some("zz")),
    ("R13", Some("zb")),
];

/// The markers [`PG_BODY`] writes to stderr, in order: before `G`, and once a settle after its
/// reading has passed.
const PG_MARKERS: [&str; 2] = ["PG_M1_BEFORE_G", "PG_M2_AFTER_G"];

/// What each of [`PG_BODY`]'s exit codes means, for failure messages.
const PG_CODES: &str = "Exit 180: gdbus is not on PATH. 181 to 194: the page answered no \
     reading R0 to R13, in order: gdbus's Activate of the page-script action exited non-zero, or \
     the app logged no further answer line. 195: R0 named no `near` or `far` paragraph.";

/// Body of [`preview_pager_keys_scroll_the_page_under_cage`], appended to [`POINTER_PREAMBLE`],
/// [`EXTRAS_HELPERS`] and [`PG_HELPERS`].
///
/// Open [`PG_DOC_FILE`], preview it in place and click its page; R0, which wraps nothing and
/// names `near` and `far`. Then each key of [`PG_READINGS`] in turn, a settle and its reading:
/// `j`, `k`, `5j`, `<C-d>` and `<C-f>`, R5 wrapping `scrollTo` after it reads; M1, `G`, R6, an
/// idle settle, M2; `gg`, `{near}G`, `gg`, `{far}G`, `zt`, `zz` and `zb`.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `180` | `gdbus` is not on `PATH` |
/// | `181` to `194` | the page answered no reading R0 to R13 |
/// | `195` | R0 named no `near` or `far` paragraph |
const PG_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome pager smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 180
fi

nvim_ex "e $PG_DOC"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
pg_click
pg_read "$PG_R0" 181
near=$(grep -F -- "$PG_PREFIX" "$PG_LOG" | grep -F '"label":"R0"' \
    | sed -n 's/.*"near":\([0-9][0-9]*\).*/\1/p' | head -n 1)
far=$(grep -F -- "$PG_PREFIX" "$PG_LOG" | grep -F '"label":"R0"' \
    | sed -n 's/.*"far":\([0-9][0-9]*\).*/\1/p' | head -n 1)
if [ -z "$near" ] || [ -z "$far" ]; then
    echo "wolf-gnome pager smoke: R0 named no near or far paragraph." >&2
    exit 195
fi

# --- Cells, halves and viewports -------------------------------------------------
wtype -- j
sleep "$KEY_SETTLE"
pg_read "$PG_R1" 182
wtype -- k
sleep "$KEY_SETTLE"
pg_read "$PG_R2" 183
wtype -- 5j
sleep "$KEY_SETTLE"
pg_read "$PG_R3" 184
wtype -M ctrl -k d -m ctrl
sleep "$KEY_SETTLE"
pg_read "$PG_R4" 185
wtype -M ctrl -k f -m ctrl
sleep "$KEY_SETTLE"
pg_read "$PG_R5" 186

# --- G, then a stretch with no key -----------------------------------------------
echo "$PG_M1" >&2
wtype -- G
sleep "$KEY_SETTLE"
pg_read "$PG_R6" 187
sleep "$KEY_SETTLE"
echo "$PG_M2" >&2

# --- gg and {count}G ---------------------------------------------------------------
wtype -- gg
sleep "$KEY_SETTLE"
pg_read "$PG_R7" 188
wtype -- "${near}G"
sleep "$KEY_SETTLE"
pg_read "$PG_R8" 189
wtype -- gg
sleep "$KEY_SETTLE"
pg_read "$PG_R9" 190
wtype -- "${far}G"
sleep "$KEY_SETTLE"
pg_read "$PG_R10" 191

# --- The z family ------------------------------------------------------------------
wtype -- zt
sleep "$KEY_SETTLE"
pg_read "$PG_R11" 192
wtype -- zz
sleep "$KEY_SETTLE"
pg_read "$PG_R12" 193
wtype -- zb
sleep "$KEY_SETTLE"
pg_read "$PG_R13" 194

hsend quit
exit 0
"#;

/// **Keys typed in a preview pane scroll its page as a pager's do: `j`, `k` and `5j` by cells,
/// `<C-d>` by half the viewport and `<C-f>` by the viewport less two, `G` to the end in one
/// `scrollTo` with the cursor kept on the last line, `gg` to the top, `{count}G` by the least
/// scroll near and to the middle far, and `zt`, `zz` and `zb` align the cursor's place.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`PG_BODY`] previews [`PG_DOC_FILE`] and types the keys of
/// [`PG_READINGS`], the page answering each reading in turn and [`PG_MARKERS`] splitting the
/// cage log. The window is the one R0's answer names. `top(k)` and `bottom(k)` are paragraph
/// `k`'s place in R0, which no scroll moves, `y(Rk)` a reading's `scrollY`, and `max` R0's
/// `scrollHeight − innerHeight`.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; each marker is one whole line of the cage log, in order; every page-script and pager line parses; every reading has one answer, all from one window | precondition |
/// | — | R0 stands at 0 with a place for every paragraph; its `near` is the paragraph furthest below the viewport whose place's bottom lies at most `ceil(n / 2)` cells below it, and its `far` the next, whose lies more | premise |
/// | PG1 | `y(R1)` is `round(y(R0) + cell)` | discriminator |
/// | PG2 | `y(R2)` is `y(R0)` | discriminator |
/// | PG3 | `y(R3)` is `round(y(R0) + 5 × cell)` | discriminator |
/// | PG4 | `y(R4)` is `round(y(R3) + floor(n / 2) × cell)`, clamped | discriminator |
/// | PG5 | `y(R5)` is `round(y(R4) + max(n − 2, 1) × cell)`, clamped | discriminator |
/// | PG6 | `y(R6)` is `max`, R6's calls are `[max]`, and the window's pager lines between M1 and M2 are at least one, each on the last line | discriminator |
/// | PG7 | `y(R7)` is 0 | discriminator |
/// | PG8 | `y(R8)` is `ceil(bottom(near) − innerHeight)` | discriminator |
/// | — | `y(R9)` is 0 | premise |
/// | PG9 | `y(R10)` is `round((top(far) + bottom(far) − innerHeight) / 2)`, clamped | discriminator |
/// | PG10 | `y(R11)` is `floor(top(far))`, `y(R12)` that middle again and `y(R13)` `ceil(bottom(far) − innerHeight)`, each clamped | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - The page runs past every step, so no step but `G`'s is clamped to the end: R0's premise row
///   checks that R5's target lies below `max`.
#[test]
fn preview_pager_keys_scroll_the_page_under_cage() {
    const SMOKE: &str = "preview_pager_keys_scroll_the_page_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_pg_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_pg_unused.png");
    let scripts: Vec<(&str, PathBuf)> = PG_READINGS
        .iter()
        .map(|&(label, _)| {
            let after = match label {
                "R0" => PG_NEAR_FAR,
                "R5" => PG_WRAP,
                _ => "",
            };
            let script = pg_script(label, "", after);
            (
                label,
                write_pg_script(SMOKE, &runtime_dir, "wolf_gnome_pg", label, &script),
            )
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{PG_HELPERS}\n{PG_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    pg_env(&mut cmd, &runtime_dir);
    for (label, path) in &scripts {
        cmd.env(format!("PG_{label}"), path);
    }
    for (n, marker) in PG_MARKERS.iter().enumerate() {
        cmd.env(format!("PG_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview pager scenario");

    // --- Preconditions ----------------------------------------------------------------
    let log = PgLog::read(SMOKE, &runtime_dir, &PG_MARKERS);
    log.print(SMOKE);
    pg_require_success(SMOKE, status, &PG_EXITS, PG_CODES, &cwd, &out_png);
    log.require_markers(SMOKE, &PG_MARKERS);
    let win = log
        .win("R0")
        .unwrap_or_else(|| panic!("{SMOKE}: precondition: the page answered no reading R0"));
    let r = |label: &str| {
        log.reading(label).unwrap_or_else(|| {
            panic!("{SMOKE}: precondition: the page answered no reading {label}")
        })
    };
    for &(label, _) in &PG_READINGS {
        assert_eq!(
            log.win(label),
            Some(win),
            "{SMOKE}: precondition: every reading must come from window {win}'s page, R0's; \
             {label} came from {:?}",
            log.win(label)
        );
    }
    let r0 = r("R0");
    let y = |label: &str| r(label).scroll_y;
    let n = r0.cells();
    let below = (n / 2.0).ceil();
    let cells_below = |k: usize| {
        r0.place(k).map_or(0.0, |(_, bottom)| {
            ((bottom - r0.scroll_y - r0.inner) / r0.cell).ceil()
        })
    };
    let near_k = r0.near.unwrap_or(0);
    let far_k = r0.far.unwrap_or(0);
    let r5_target = r0.clamp((y("R4") + (n - 2.0).max(1.0) * r0.cell).round());
    let chosen = (1..=PG_PARAGRAPHS).rfind(|&k| cells_below(k) > 0.0 && cells_below(k) <= below);
    assert!(
        r0.scroll_y == 0.0
            && r0.shows_every_paragraph()
            && chosen == Some(near_k)
            && far_k == near_k + 1
            && cells_below(far_k) > below
            && r5_target < r0.scroll_max(),
        "{SMOKE}: premise: R0 must stand at 0 with a place for every paragraph, name as near \
         the paragraph furthest below the viewport within ceil(n / 2) = {below} cells, {chosen:?} \
         by the boxes, and as far the next, past it, and R5's target {r5_target} must lie below \
         the page's end; R0 is {}, its near {near_k} {} cells below and its far {far_k} {} cells \
         below",
        r0.summary(),
        cells_below(near_k),
        cells_below(far_k)
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let at = |id: &str, label: &str, want: f64, failures: &mut Vec<String>, what: &str| {
        pt_check(failures, id, near(y(label), want), || {
            format!(
                "{what} must scroll the page to {want}; {label}'s scrollY is {}. {}",
                y(label),
                r(label).summary()
            )
        });
    };
    at(
        "PG1",
        "R1",
        r0.clamp((r0.scroll_y + r0.cell).round()),
        &mut failures,
        "`j` from R0",
    );
    at("PG2", "R2", r0.scroll_y, &mut failures, "`k` after `j`");
    at(
        "PG3",
        "R3",
        r0.clamp((r0.scroll_y + 5.0 * r0.cell).round()),
        &mut failures,
        "`5j` from R2",
    );
    at(
        "PG4",
        "R4",
        r0.clamp((y("R3") + (n / 2.0).floor() * r0.cell).round()),
        &mut failures,
        "`<C-d>` from R3, floor(n / 2) cells,",
    );
    at(
        "PG5",
        "R5",
        r5_target,
        &mut failures,
        "`<C-f>` from R4, max(n − 2, 1) cells,",
    );

    let end = r0.scroll_max();
    let lines = log.lines_between(win, 1, 2);
    let calls = r("R6").calls.clone();
    pt_check(
        &mut failures,
        "PG6",
        near(y("R6"), end)
            && calls
                .as_deref()
                .is_some_and(|c| c.len() == 1 && near(c[0], end))
            && !lines.is_empty()
            && lines.iter().all(|&line| line as usize == PG_PARAGRAPHS),
        || {
            format!(
                "`G` must scroll the page to its end, {end}, in one scrollTo of the page logic's, \
                 and leave the cursor on the last line, {PG_PARAGRAPHS}, through an idle settle; \
                 R6 is {}, and the window's pager lines between M1 and M2 put the cursor on \
                 lines {lines:?}. A line other than {PG_PARAGRAPHS} after `G`'s means the cursor \
                 moved once the page stood at the end",
                r("R6").summary()
            )
        },
    );
    at("PG7", "R7", 0.0, &mut failures, "`gg` from the end");
    let near_want = r0
        .place(near_k)
        .map_or(f64::NAN, |(_, bottom)| r0.clamp((bottom - r0.inner).ceil()));
    at(
        "PG8",
        "R8",
        near_want,
        &mut failures,
        &format!(
            "`{near_k}G` from the top, {} cells below,",
            cells_below(near_k)
        ),
    );
    pt_check(&mut failures, "premise", near(y("R9"), 0.0), || {
        format!(
            "premise: `gg` after `{near_k}G` must scroll the page to its top; R9 is {}",
            r("R9").summary()
        )
    });
    let far_want = r0.centred(far_k).unwrap_or(f64::NAN);
    at(
        "PG9",
        "R10",
        far_want,
        &mut failures,
        &format!(
            "`{far_k}G` from the top, {} cells below,",
            cells_below(far_k)
        ),
    );
    if let Some((top, bottom)) = r0.place(far_k) {
        for (label, want, key) in [
            ("R11", r0.clamp(top.floor()), "zt"),
            ("R12", far_want, "zz"),
            ("R13", r0.clamp((bottom - r0.inner).ceil()), "zb"),
        ] {
            at(
                "PG10",
                label,
                want,
                &mut failures,
                &format!(
                    "`{key}` with the cursor on paragraph {far_k}, its place {top} to {bottom},"
                ),
            );
        }
    }

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} assertion(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// --- PN41: the wheel ---------------------------------------------------------------------------

/// How many wheel detents [`PW_BODY`] sends down over the page first.
const PW_WHEEL_DETENTS: usize = 3;

/// The readings [`PW_BODY`] has the page answer, in order.
const PW_READINGS: [&str; 3] = ["W0", "W1", "W2"];

/// The markers [`PW_BODY`] writes to stderr, in order: before the wheel down, before the notch
/// up, and after its reading and an idle settle.
const PW_MARKERS: [&str; 3] = [
    "PW_M1_BEFORE_WHEEL",
    "PW_M2_BEFORE_NOTCH",
    "PW_M3_AFTER_NOTCH",
];

/// What each of [`PW_BODY`]'s exit codes means, for failure messages.
const PW_CODES: &str = "Exit 200: gdbus is not on PATH. 201 to 203: the page answered no \
     reading W0, W1 or W2: gdbus's Activate of the page-script action exited non-zero, or the app \
     logged no further answer line.";

/// Body of [`preview_pager_wheel_moves_the_cursor_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`PG_HELPERS`].
///
/// Open [`PG_DOC_FILE`], preview it in place and click its page, which leaves the pointer over
/// it; W0, which wraps `scrollTo` after it reads, M1. Wheel [`PW_WHEEL_DETENTS`] detents down,
/// W1, an idle settle, M2; wheel one detent up, W2, an idle settle, M3.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `200` | `gdbus` is not on `PATH` |
/// | `201` to `203` | the page answered no reading W0, W1 or W2 |
const PW_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome pager smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 200
fi

nvim_ex "e $PG_DOC"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
pg_click
pg_read "$PW_W0" 201
echo "$PW_M1" >&2

n=0
while [ "$n" -lt "$PW_DETENTS" ]; do
    hstep axis "$PW_AXIS" 1
    n=$((n + 1))
done
sleep "$KEY_SETTLE"
pg_read "$PW_W1" 202
sleep "$KEY_SETTLE"
echo "$PW_M2" >&2

hstep axis "-$PW_AXIS" -1
sleep "$KEY_SETTLE"
pg_read "$PW_W2" 203
sleep "$KEY_SETTLE"
echo "$PW_M3" >&2

hsend quit
exit 0
"#;

/// **A wheel over a preview's page that takes the scratch cursor's place out of view moves the
/// cursor onto the first paragraph wholly in view at each view its scroll brings, rising to the
/// first in view where the scroll stops, and the page logic scrolls nothing for it; a notch that
/// keeps the cursor's paragraph in view moves no cursor.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`PW_BODY`] previews [`PG_DOC_FILE`], wheels its page down and
/// one notch back up, the page answering [`PW_READINGS`] in turn and [`PW_MARKERS`] splitting the
/// cage log. The window is the one W0's answer names, and `first` is W1's first paragraph wholly
/// in view. "The cursor's lines between `Ma` and `Mb`" are the cursor lines of the window's
/// [`PG_PAGER_PREFIX`] lines there.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; each marker is one whole line of the cage log, in order; every page-script and pager line parses; every reading has one answer, all from one window | precondition |
/// | — | W0 stands at 0 with a place for every paragraph; W1 stands below the first line's place's top; W2 stands above W1 and holds `first`'s place wholly in view | premise |
/// | PW1 | the cursor's lines between M1 and M2, deduplicated, are not empty, each greater than the one before, and the last `first` | discriminator |
/// | PW2 | W1's calls are none | discriminator |
/// | PW3 | the cursor's lines between M2 and M3 are each `first`, and its last line before M3 is `first` | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc.
#[test]
fn preview_pager_wheel_moves_the_cursor_under_cage() {
    const SMOKE: &str = "preview_pager_wheel_moves_the_cursor_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_pg_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_pw_unused.png");
    let scripts: Vec<(&str, PathBuf)> = PW_READINGS
        .iter()
        .map(|&label| {
            let after = if label == "W0" { PG_WRAP } else { "" };
            let script = pg_script(label, "", after);
            (
                label,
                write_pg_script(SMOKE, &runtime_dir, "wolf_gnome_pw", label, &script),
            )
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{PG_HELPERS}\n{PW_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    pg_env(&mut cmd, &runtime_dir);
    cmd.env("PW_DETENTS", PW_WHEEL_DETENTS.to_string())
        .env("PW_AXIS", SCROLL_AXIS_VALUE);
    for (label, path) in &scripts {
        cmd.env(format!("PW_{label}"), path);
    }
    for (n, marker) in PW_MARKERS.iter().enumerate() {
        cmd.env(format!("PW_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview wheel scenario");

    // --- Preconditions ----------------------------------------------------------------
    let log = PgLog::read(SMOKE, &runtime_dir, &PW_MARKERS);
    log.print(SMOKE);
    pg_require_success(SMOKE, status, &PW_EXITS, PW_CODES, &cwd, &out_png);
    log.require_markers(SMOKE, &PW_MARKERS);
    let win = log
        .win("W0")
        .unwrap_or_else(|| panic!("{SMOKE}: precondition: the page answered no reading W0"));
    let r = |label: &str| {
        log.reading(label).unwrap_or_else(|| {
            panic!("{SMOKE}: precondition: the page answered no reading {label}")
        })
    };
    for label in PW_READINGS {
        assert_eq!(
            log.win(label),
            Some(win),
            "{SMOKE}: precondition: every reading must come from window {win}'s page, W0's; \
             {label} came from {:?}",
            log.win(label)
        );
    }
    let (w0, w1, w2) = (r("W0"), r("W1"), r("W2"));
    let first = w1.first_in_view();
    let first_top = w0.place(1).map_or(f64::NAN, |(top, _)| top);
    let kept = first
        .and_then(|k| w2.place(k))
        .is_some_and(|(top, bottom)| top >= w2.scroll_y && bottom <= w2.scroll_y + w2.inner);
    assert!(
        w0.scroll_y == 0.0
            && w0.shows_every_paragraph()
            && w1.scroll_y > first_top
            && first.is_some_and(|k| k > 1)
            && w2.scroll_y < w1.scroll_y
            && kept,
        "{SMOKE}: premise: W0 must stand at 0 with a place for every paragraph, the wheel take \
         W1 below the first line's place's top {first_top}, so the cursor's place leaves the \
         view, and the notch take W2 back above W1 with W1's first paragraph in view, {first:?}, \
         still wholly in it; W0 is {}, W1 {}, W2 {}",
        w0.summary(),
        w1.summary(),
        w2.summary()
    );
    let first = first.expect("the premise holds only with a first paragraph in view");

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let before = log.line_before(win, 1);
    let mut changes = log.lines_between(win, 1, 2);
    changes.dedup();
    let rises = changes.windows(2).all(|pair| pair[0] < pair[1]);
    let ends = changes.last() == Some(&(first as u32));
    pt_check(
        &mut failures,
        "PW1",
        !changes.is_empty() && rises && ends,
        || {
            format!(
                "the wheel to W1's scrollY {} must move the cursor through rising lines that end \
                 on {first}, the first paragraph wholly in view; the window's last pager line \
                 before M1 puts it on {before:?}, None for none, and those between M1 and M2 on \
                 {changes:?}, deduplicated. [] means no pager presentation was handed after the \
                 wheel, a fall that a view moved the cursor back, and a last line other than \
                 {first} that the drag did not end on the first paragraph wholly in view",
                w1.scroll_y
            )
        },
    );
    pt_check(
        &mut failures,
        "PW2",
        w1.calls.as_deref().is_some_and(<[f64]>::is_empty),
        || {
            format!(
                "the page logic must make no scrollTo for the wheel or the cursor's move; W1's \
                 calls are {:?}, None meaning W0 never wrapped scrollTo",
                w1.calls
            )
        },
    );
    let kept_lines = log.lines_between(win, 2, 3);
    let last = log.line_before(win, 3);
    pt_check(
        &mut failures,
        "PW3",
        last == Some(first as u32) && kept_lines.iter().all(|&line| line as usize == first),
        || {
            format!(
                "a notch up to W2's scrollY {}, which keeps paragraph {first}'s place in view, \
                 must leave the cursor on {first}; the window's pager lines between M2 and M3 \
                 put it on {kept_lines:?}, and its last before M3 on {last:?}, None for none",
                w2.scroll_y
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} assertion(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

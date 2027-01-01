//! The edit-in-place click smokes: each press, drag and release of the primary button over the
//! page of an edit pane that edits in place reaches core with the page's answer for its point
//! (`specs/edit-in-place.md#clicks`). So a click on rendered text places the cursor and keeps its
//! unit's top where it stood, a click on the slot's rows places it at the cell and one in a row's
//! indent at the row's first cell, a drag across the rows selects in Neovim and starts no page
//! selection, a drag across rendered text is the page's own, a click in a pane that is not active
//! makes it active and places its cursor, a link is followed but with Alt held, and a preview's
//! page asks nothing. The IDs are those of macOS's `EditInPlaceClickTests`.
//!
//! The pointer is real: `wolf-pointer-inject` moves, presses and releases under `cage`, as the
//! pointer smokes inject it. Each point comes from the page: a page script, run through the
//! test-only page-script action as in `edit_in_place_view`, answers it as an output pixel, the
//! view's origin plus the point in the page's viewport rounded, and the scenario reads it off the
//! answer line. The view's origin is the pane area's corner moved down by the strip's height,
//! since the view sits below the strip. Readbacks the captive Neovim writes give the
//! cursor, the page-script answers and the active-range log give the page, and the pane's mouse
//! log, the `wolf-page-mouse:` lines `page_presentation::ACTIVE_RANGE_LOG_ENV` turns on, gives
//! what went to core. Nothing is captured or OCRed.
//!
//! ## Premises about the components
//!
//! - Under `cage`, WebKitGTK gives a page's `mousedown` the point the view's own gesture saw, in
//!   the view's coordinates, and each move with the button held reaches the page as a `mousemove`
//!   with `buttons & 1`. A drag from a press the page cancels selects no page text, also where it
//!   crosses rendered text, while one from a press on rendered text selects what it crosses. With
//!   Alt held by `wtype -M alt`, a press reports `altKey` and the link's navigation carries
//!   `GDK_ALT_MASK`. The probe's command and what it printed are in
//!   `notes/edit-in-place-measurements-clicks.md#webkitgtks-pointer-events`.
//! - A press and a drag that reach Neovim together select nothing
//!   (`notes/edit-in-place-measurements-clicks.md#queued-mouse-events`), so the drag across the
//!   rows waits a settle after its press.
//! - A release at another cell after a press, with no drag between, makes the selection a drag
//!   there makes, so the drag across the rows reads the rows before its release. The same probe
//!   showed that Neovim paints no `Visual` on the cursor's cell: with the cursor at row 1, column
//!   6, it drew `grid_line 2 1 0 [["delta ",44],["",0]]`
//!   (`notes/edit-in-place-measurements-clicks.md#a-release-after-a-press-with-no-drag`).
//! - The caret nearest a word's centre lies inside the word, `[["bravo",3],["bravo",2]]` on both
//!   engines (`notes/edit-in-place-measurements-clicks.md#each-kind-of-point`), so a click there
//!   lands in the word's source.

use super::edit_in_place_frames::{FR_HELPERS, FR_PAGE_SETTLE};
use super::edit_in_place_view::{fv_rgb, SlLog, GK_PAGE_SCRIPT_EXIT, SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::preview_appearance::preview_theme_pane_area;
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::page_presentation::{ACTIVE_RANGE_LOG_ENV, PAGE_READING_JS};

/// The subdirectory the fixtures live in, so the link's href resolves against the page's base
/// alone.
const CK_DIR: &str = "ckdir";

/// The Markdown buffer the smokes edit in place. Its name carries no asserted term.
const CK_DOC_FILE: &str = "ckdir/ckdoc.md";

/// The file [`CK_LINK_LINE`] points at, which exists, so a click on the link that is followed
/// has a file to open.
const CK_INTO_FILE: &str = "ckdir/ckinto.md";

/// Line 69 of [`ck_lines`]: a paragraph holding a link to [`CK_INTO_FILE`], relative to the
/// source.
const CK_LINK_LINE: &str = "See the [Lima link](ckinto.md) here.";

/// The start of each line the pane's mouse log writes: `page_presentation::MOUSE_LOG_PREFIX`,
/// re-typed so a rename of the crate's is retyped here.
const CK_MOUSE_PREFIX: &str = "wolf-page-mouse:";

/// The text the page's toast gives a clicked local file, as `:messages` holds it: the start of
/// `preview_link::IN_PLACE_LINKED_FILE_REFUSAL` as the toast capitalizes it, re-typed so the
/// count is no comparison with the crate's own constant.
const CK_LINK_REFUSAL: &str = "Link not followed: an edit pane's page opens no linked file";

/// The background seeded for `Visual`, which no other group of the smokes' Neovim paints.
const CK_VISUAL_BG: &str = "#5f2fa0";

/// The computed `backgroundColor` of an element that paints no background.
const CK_TRANSPARENT: &str = "rgba(0, 0, 0, 0)";

/// What `String(getSelection())` reads after CK4's drag, from one pixel inside the left edge of
/// `paragraph` to one pixel inside the right edge of `31` in `Filler paragraph 31.`, as a run of
/// this smoke measured it.
const CK_DRAG_SELECTION: &str = "paragraph 31";

/// How far two lengths may sit apart and still be equal, in CSS pixels: a scroll the page makes
/// is a whole pixel, and the page rounds the one that keeps a clicked unit's top.
const CK_TOLERANCE_PX: f64 = 1.0;

/// The lines of [`CK_DOC_FILE`], as the module's fixture table gives them: a heading, a
/// paragraph of five lines, 30 fillers, [`CK_LINK_LINE`], a second paragraph of five lines,
/// 10 more fillers and a last paragraph, each but the last with a blank line after it.
fn ck_lines() -> Vec<String> {
    let mut lines = vec!["# Alpha heading".to_owned(), String::new()];
    let five = |word: &str, upper: &str| {
        ["one", "two", "three", "four", "five"]
            .iter()
            .enumerate()
            .map(|(k, n)| format!("{} line {n}", if k == 0 { upper } else { word }))
            .collect::<Vec<_>>()
    };
    lines.extend(five("kilo", "Kilo"));
    lines.push(String::new());
    for k in 1..=30 {
        lines.extend([format!("Filler paragraph {k:02}."), String::new()]);
    }
    lines.extend([CK_LINK_LINE.to_owned(), String::new()]);
    lines.extend(five("mike", "Mike"));
    lines.push(String::new());
    for k in 31..=40 {
        lines.extend([format!("Filler paragraph {k:02}."), String::new()]);
    }
    lines.push("Zulu paragraph".to_owned());
    lines
}

/// The text of [`CK_DOC_FILE`]: [`ck_lines`], each ended by a newline.
fn ck_body() -> String {
    ck_lines().iter().map(|line| format!("{line}\n")).collect()
}

/// [`ck_body`]'s units, written out by hand: `1-2`, `3-8`, filler k's `(7+2k)-(8+2k)` for k from
/// 1 to 30, `69-70`, `71-76`, filler k's `(15+2k)-(16+2k)` for k from 31 to 40, and `97-97`.
fn ck_units() -> Vec<(u32, u32)> {
    let mut units = vec![(1, 2), (3, 8)];
    units.extend((1..=30).map(|k| (7 + 2 * k, 8 + 2 * k)));
    units.extend([(69, 70), (71, 76)]);
    units.extend((31..=40).map(|k| (15 + 2 * k, 16 + 2 * k)));
    units.push((97, 97));
    units
}

/// Panics as a premise of `smoke` unless [`ck_body`]'s unit table is [`ck_units`], which the
/// assertions name, and the lines they name hold the text they say.
fn assert_ck_units(smoke: &str) {
    let table: Vec<(u32, u32)> = unit_table(&ck_body())
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table,
        ck_units(),
        "{smoke}: premise: {CK_DOC_FILE}'s unit table must be the units the assertions name"
    );
    let lines = ck_lines();
    for (line, text) in [
        (3, "Kilo line one"),
        (11, "Filler paragraph 02."),
        (69, CK_LINK_LINE),
        (73, "mike line three"),
        (74, "mike line four"),
        (77, "Filler paragraph 31."),
        (97, "Zulu paragraph"),
    ] {
        assert_eq!(
            lines.get(line - 1).map(String::as_str),
            Some(text),
            "{smoke}: premise: line {line} of {CK_DOC_FILE} must be the line the assertions name"
        );
    }
    assert!(
        CK_LINK_LINE.contains("](ckinto.md)") && CK_INTO_FILE == format!("{CK_DIR}/ckinto.md"),
        "{smoke}: premise: CK_LINK_LINE = {CK_LINK_LINE:?} must point at CK_INTO_FILE = \
         {CK_INTO_FILE:?} relative to the source"
    );
}

/// Writes [`ck_body`] as [`CK_DOC_FILE`] and a target for its link as [`CK_INTO_FILE`].
fn write_ck_doc(smoke: &str, cwd: &Path) {
    let dir = cwd.join(CK_DIR);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| {
        panic!(
            "{smoke}: failed to create the fixture subdirectory {}: {e}",
            dir.display()
        )
    });
    let body = ck_body();
    // The writer ends the file in a newline of its own, so the body gives it one fewer.
    let body = body.strip_suffix('\n').unwrap_or(&body);
    write_relaunch_fixtures(
        smoke,
        cwd,
        &[
            (CK_DOC_FILE, body),
            (CK_INTO_FILE, "# Into\n\nThe linked file."),
        ],
    );
}

/// The page script of every reading, before its fields are filled in: `@OX@` and `@OY@` are the
/// view's origin in the output, `@BODY@` may scroll and sets `target`, `points` and `extra`, and
/// `@READING@` is `page_presentation::PAGE_READING_JS`. It answers one JSON string of its label,
/// `target`, each of `points` as an output pixel `[x, y]`, `null` for a point outside the
/// viewport, `extra`, `view` as `[innerWidth, innerHeight]` and `page`, the active-range log's
/// reading.
///
/// `textBox(unit, text, from, to)` answers the box of `text`'s characters `from` to `to` in the
/// first text node holding `text` inside `unit`'s laid-out element outside `.wolf-slot`.
const CK_SCRIPT_TEMPLATE: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var target = null;
  var points = {};
  var extra = {};
  var at = function (x, y) {
    var inside = x >= 0 && x < innerWidth && y >= 0 && y < innerHeight;
    return inside ? [Math.round(@OX@ + x), Math.round(@OY@ + y)] : null;
  };
  var middle = function (b) { return b ? at(b.left + b.width / 2, b.top + b.height / 2) : null; };
  var unitOf = function (unit) {
    var tagged = document.querySelectorAll('[data-wolf-unit]');
    for (var i = 0; i < tagged.length; i++) {
      var e = tagged[i];
      if (e.getAttribute('data-wolf-unit').indexOf(unit + ' ') === 0 && !e.closest('.wolf-slot')
          && e.getClientRects().length > 0) { return e; }
    }
    return null;
  };
  var textBox = function (unit, text, from, to) {
    var e = unitOf(unit);
    var walker = e ? document.createTreeWalker(e, NodeFilter.SHOW_TEXT) : null;
    for (var n = walker ? walker.nextNode() : null; n; n = walker.nextNode()) {
      var i = n.data.indexOf(text);
      if (i < 0) { continue; }
      var r = document.createRange();
      r.setStart(n, i + from);
      r.setEnd(n, i + to);
      return r.getBoundingClientRect();
    }
    return null;
  };
  @BODY@
  return JSON.stringify({ label: '@LABEL@', target: target, points: points, extra: extra,
    view: [innerWidth, innerHeight], page: JSON.parse(@READING@) });
})()"#;

/// The reading that has the page keep the point of each `mousemove` it is given, for
/// [`CK_SEEN_BODY`].
const CK_HOVER_BODY: &str = r#"
  document.addEventListener('mousemove', function (e) {
    window.__ckSeen = [e.clientX, e.clientY];
  }, true);"#;

/// The reading of the point of the last `mousemove` the page was given, under `extra.seen`.
const CK_SEEN_BODY: &str = r#"
  extra.seen = window.__ckSeen || null;"#;

/// CK1's first reading: scrolls the top of `71-76`'s rendered paragraph to the viewport's middle
/// and answers the centre of its `three`.
const CK_R1_BODY: &str = r#"
  var mike = unitOf('71-76');
  if (mike) {
    target = Math.round(window.scrollY + mike.getBoundingClientRect().top - innerHeight / 2);
    window.scrollTo(0, target);
  }
  points.ckA = middle(textBox('71-76', 'three', 0, 5));"#;

/// CK2's reading: the centre and the box of `cell(3, 5)`.
const CK_R2_BODY: &str = r#"
  var c = logic ? logic.cell(3, 5) : null;
  points.ckA = middle(c);
  extra.cell = c;"#;

/// CK13's reading: the point midway between the content column's left edge and the slot's, at
/// the middle height of `cell(2, 0)`, and under `extra.indent` the column's left edge, the slot's
/// and that cell's width, each in the viewport.
const CK_R13_BODY: &str = r#"
  var body = getComputedStyle(document.body);
  var column = document.body.getBoundingClientRect().left + parseFloat(body.paddingLeft)
    + parseFloat(body.borderLeftWidth);
  var slot = document.querySelector('.wolf-slot');
  var left = slot ? slot.getBoundingClientRect().left : null;
  var c = logic ? logic.cell(2, 0) : null;
  extra.indent = [column, left, c ? c.width : null];
  points.ckA = c && left !== null ? at((column + left) / 2, c.top + c.height / 2) : null;"#;

/// CK3's first reading: the centres of `cell(0, 2)` and `cell(2, 8)`, and of `here.` in the link's
/// rendered paragraph.
const CK_R3_BODY: &str = r#"
  points.ckA = middle(logic ? logic.cell(0, 2) : null);
  points.ckB = middle(logic ? logic.cell(2, 8) : null);
  points.ckC = middle(textBox('69-70', 'here.', 0, 5));"#;

/// The reading of each slot row's `data-row` and its runs, each as its first column, its cells
/// and its computed `backgroundColor`, under `extra.runs`.
const CK_RUNS_BODY: &str = r#"
  var m = logic ? logic.metrics() : null;
  extra.runs = m ? Array.prototype.map.call(document.querySelectorAll('.wolf-slot .wolf-row'),
    function (row) {
      return [Number(row.getAttribute('data-row')), Array.prototype.map.call(row.children,
        function (run) {
          return [Math.round(parseFloat(run.style.left) / m.width),
            Math.round(parseFloat(run.style.width) / m.width),
            getComputedStyle(run).backgroundColor];
        })];
    }) : null;"#;

/// The reading of the page's own selection, under `extra.selection`.
const CK_SELECTION_BODY: &str = r#"
  extra.selection = String(getSelection());"#;

/// CK4's first reading: one pixel inside the left edge of `paragraph` and one inside the right
/// edge of `31` in `Filler paragraph 31.`, each at the word's middle height.
const CK_R4_BODY: &str = r#"
  var word = textBox('77-78', 'Filler paragraph 31.', 7, 16);
  var number = textBox('77-78', 'Filler paragraph 31.', 17, 19);
  points.ckA = word ? at(word.left + 1, word.top + word.height / 2) : null;
  points.ckB = number ? at(number.right - 1, number.top + number.height / 2) : null;"#;

/// CK6's reading: the centre of `Lima link`, the link's text.
const CK_R6_BODY: &str = r#"
  points.ckA = middle(textBox('69-70', 'Lima link', 0, 9));"#;

/// Smoke B's first reading: the centre of `paragraph` in `Filler paragraph 02.`.
const CK_B1_BODY: &str = r#"
  points.ckA = middle(textBox('11-12', 'Filler paragraph 02.', 7, 16));"#;

/// The page script of the reading `label` with `body`, for a view whose origin in the output is
/// `origin`.
fn ck_script(label: &str, body: &str, origin: (f64, f64)) -> String {
    CK_SCRIPT_TEMPLATE
        .replace("@BODY@", body)
        .replace("@LABEL@", label)
        .replace("@OX@", &origin.0.to_string())
        .replace("@OY@", &origin.1.to_string())
        .replace("@READING@", PAGE_READING_JS)
}

/// The view's origin in the output for a pane at the pane area's corner: the area's `x`, and its
/// `y` plus the strip's height.
fn ck_origin() -> (f64, f64) {
    let (area_x, area_y, _, _) = preview_theme_pane_area();
    let strip_h = smoke_strip_layout(&cell_metrics_for_smoke()).height;
    (area_x, area_y + strip_h)
}

/// Writes each `(label, body)` of `readings` as a script in `runtime_dir`, and answers each
/// label with its path.
fn write_ck_scripts(
    smoke: &str,
    runtime_dir: &Path,
    tag: &str,
    readings: &[(&'static str, &str)],
) -> Vec<(&'static str, PathBuf)> {
    let origin = ck_origin();
    readings
        .iter()
        .map(|&(label, body)| {
            let path = runtime_dir.join(format!("wolf_gnome_ck_{tag}_{label}.js"));
            std::fs::write(&path, ck_script(label, body, origin)).unwrap_or_else(|e| {
                panic!(
                    "{smoke}: failed to write the script {}: {e}",
                    path.display()
                )
            });
            (label, path)
        })
        .collect()
}

/// Shell helpers the bodies here use, after [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`],
/// [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// `ck_point <key>` prints the output pixel `<x> <y>` that the last page-script answer gives at
/// `<key>` of its `points`, and exits 16 when it gives none there, as for a point outside the
/// viewport. `ck_click "<x> <y>"` moves the pointer there, presses and releases the primary
/// button, and settles.
pub(crate) const CK_HELPERS: &str = r#"
ck_point() {
    _ck_p=$(grep -F -- "$SL_PREFIX" "$SL_LOG" | tail -n 1 \
        | sed -n "s/.*\"$1\":\[\([0-9][0-9]*\),\([0-9][0-9]*\)\].*/\1 \2/p")
    if [ -z "$_ck_p" ]; then
        echo "wolf-gnome click smoke: the last page-script answer gives no point $1." >&2
        exit 16
    fi
    echo "$_ck_p"
}

ck_click() {
    hsend motion $1
    hstep press "$BTN_LEFT"
    hsend release "$BTN_LEFT"
    sleep "$MOVE_SETTLE"
}
"#;

/// What each of the bodies' exit codes means, for failure messages.
const CK_CODES: &str = "Exit 14: Neovim did not answer a readback, which the cage log names \
     by its file. Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line, so the action is not installed or WOLF_SMOKE_PAGE_SCRIPT did not arm \
     it; or the last answer gave no point to press at, which the cage log names.";

/// One page-script answer of the smokes here: the window whose page ran it and the answer.
struct CkAnswer {
    /// The window whose page ran it.
    win: i64,
    /// The answer, as [`CK_SCRIPT_TEMPLATE`] describes it.
    value: Value,
}

impl CkAnswer {
    /// The answer labelled `label` in `log`. Panics as a precondition unless there is exactly
    /// one and it is JSON.
    fn read(log: &SlLog, smoke: &str, label: &str) -> Self {
        let answer = log.answer(smoke, label);
        let value = serde_json::from_str(&answer.raw).unwrap_or_else(|e| {
            panic!(
                "{smoke}: precondition: {label}'s answer must be JSON: {e}; it is {}",
                answer.raw
            )
        });
        Self {
            win: answer.win,
            value,
        }
    }

    /// The number at `path` of the answer, a key that is a whole number indexing an array, `None`
    /// when it holds none there.
    fn number(&self, path: &[&str]) -> Option<f64> {
        path.iter()
            .fold(&self.value, |value, key| match key.parse::<usize>() {
                Ok(index) => &value[index],
                Err(_) => &value[*key],
            })
            .as_f64()
    }

    /// The units the page's reading hides.
    fn hidden(&self) -> Option<Vec<&str>> {
        self.value["page"]["hidden"]
            .as_array()?
            .iter()
            .map(Value::as_str)
            .collect()
    }

    /// The top of `unit`'s first laid-out element in the viewport.
    fn unit_view_top(&self, unit: &str) -> Option<f64> {
        Some(self.number(&["page", "tops", unit])? - self.number(&["page", "scroll"])?)
    }

    /// The slot's top in the viewport.
    fn slot_view_top(&self) -> Option<f64> {
        Some(self.number(&["page", "slot", "top"])? - self.number(&["page", "scroll"])?)
    }

    /// The page's own selection, as `extra.selection` reads it.
    fn selection(&self) -> Option<&str> {
        self.value["extra"]["selection"].as_str()
    }

    /// Whether the drawn cursor is filled: no border and a background.
    fn cursor_is_filled(&self) -> bool {
        let cursor = &self.value["page"]["cursor"];
        cursor["border"].as_str() == Some("none")
            && cursor["background"]
                .as_str()
                .is_some_and(|background| background != CK_TRANSPARENT)
    }

    /// For each slot row, its `data-row` and the first and last column of the runs painting
    /// `background`, as `extra.runs` reads them; rows painting none are left out.
    fn painted(&self, background: &str) -> Option<Vec<(i64, i64, i64)>> {
        let mut painted = Vec::new();
        for row in self.value["extra"]["runs"].as_array()? {
            let cols: Vec<(i64, i64)> = row[1]
                .as_array()?
                .iter()
                .filter(|run| run[2].as_str() == Some(background))
                .map(|run| Some((run[0].as_i64()?, run[0].as_i64()? + run[1].as_i64()? - 1)))
                .collect::<Option<_>>()?;
            if let (Some(first), Some(last)) = (
                cols.iter().map(|c| c.0).min(),
                cols.iter().map(|c| c.1).max(),
            ) {
                painted.push((row[0].as_i64()?, first, last));
            }
        }
        painted.sort_unstable();
        Some(painted)
    }

    /// The text the failure messages print: the answer as JSON.
    fn text(&self) -> String {
        self.value.to_string()
    }
}

/// One line of the pane's mouse log: its fields before `hit=`, and how many of the scenario's
/// markers come before it.
#[derive(Debug)]
struct CkMouse {
    /// The `win=` field.
    win: Option<i64>,
    /// The `action=` field.
    action: String,
    /// The `alt=` field.
    alt: String,
    /// How many markers come before the line.
    seen: usize,
}

/// The mouse log lines of `smoke`'s cage log in `runtime_dir`, with `markers` counted.
fn ck_mouse_lines(smoke: &str, runtime_dir: &Path, markers: &[&str]) -> Vec<CkMouse> {
    let path = runtime_dir.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{smoke}: could not read the cage log {}: {e}",
            path.display()
        )
    });
    let mut lines = Vec::new();
    let mut seen = 0;
    for line in log.lines() {
        if markers.contains(&line) {
            seen += 1;
        } else if let Some(body) = line.strip_prefix(CK_MOUSE_PREFIX) {
            let head = body.split(" hit=").next().unwrap_or_default();
            let field = |name: &str| {
                head.split_whitespace()
                    .find_map(|field| field.strip_prefix(name))
                    .unwrap_or_default()
                    .to_owned()
            };
            lines.push(CkMouse {
                win: field("win=").parse().ok(),
                action: field("action="),
                alt: field("alt="),
                seen,
            });
        }
    }
    for line in &lines {
        eprintln!("{smoke} readings: a mouse line {line:?}");
    }
    lines
}

/// The `[line, column]` a readback holds on its first two lines, `None` when it holds no such
/// pair.
fn ck_cursor(lines: &[&str]) -> Option<[i64; 2]> {
    Some([lines.first()?.parse().ok()?, lines.get(1)?.parse().ok()?])
}

/// How many lines of a `:messages` readback hold [`CK_LINK_REFUSAL`].
fn ck_refusals(lines: &[&str]) -> usize {
    lines
        .iter()
        .filter(|line| line.contains(CK_LINK_REFUSAL))
        .count()
}

/// The output pixel the pointer hovers before a reading of [`CK_SEEN_BODY`]: a quarter of the
/// pane area across and half of it down, inside the page of a pane at the area's corner.
fn ck_probe() -> (i64, i64) {
    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    (
        pixel_target(area_x + area_w / 4.0, "the hover's x"),
        pixel_target(area_y + area_h / 2.0, "the hover's y"),
    )
}

/// Panics as a premise of `smoke` unless the page's point of the hover at [`ck_probe`], as
/// `answer` reads it, lies [`ck_origin`] away from it, within [`CK_TOLERANCE_PX`]: the points
/// the page answers are then output pixels.
fn assert_ck_origin(smoke: &str, answer: &CkAnswer, label: &str) {
    let (probe_x, probe_y) = ck_probe();
    let (origin_x, origin_y) = ck_origin();
    let seen = answer
        .number(&["extra", "seen", "0"])
        .zip(answer.number(&["extra", "seen", "1"]));
    let found = seen.map(|(x, y)| (probe_x as f64 - x, probe_y as f64 - y));
    assert!(
        found.is_some_and(|(x, y)| {
            (x - origin_x).abs() <= CK_TOLERANCE_PX && (y - origin_y).abs() <= CK_TOLERANCE_PX
        }),
        "{smoke}: premise: the pointer hovering output pixel ({probe_x}, {probe_y}) must reach \
         the page at a point {origin_x}, {origin_y} less, the pane area's corner moved down by \
         the strip's height; {label} read the point {seen:?}, an origin of {found:?}"
    );
}

// --- A: clicks on one pane's page --------------------------------------------------------------

/// The readings [`CK_A_BODY`] has the page answer, in order, with what each script does.
const CK_A_READINGS: [(&str, &str); 12] = [
    ("R0", CK_HOVER_BODY),
    ("R0b", CK_SEEN_BODY),
    ("R1", CK_R1_BODY),
    ("R1b", ""),
    ("R2", CK_R2_BODY),
    ("R13", CK_R13_BODY),
    ("R3", CK_R3_BODY),
    ("R3a", CK_RUNS_BODY),
    ("R3b", CK_SELECTION_BODY),
    ("R4", CK_R4_BODY),
    ("R4b", CK_SELECTION_BODY),
    ("R6", CK_R6_BODY),
];

/// The markers [`CK_A_BODY`] writes to stderr, in order; each splits the cage log.
const CK_A_MARKERS: [&str; 7] = [
    "CK_M1_BEFORE_WORD",
    "CK_M2_AFTER_WORD",
    "CK_M3_AFTER_CELL",
    "CK_M4_AFTER_DRAG_ROWS",
    "CK_M5_AFTER_DRAG_TEXT",
    "CK_M6_BEFORE_ALT",
    "CK_M7_AFTER_ALT",
];

/// Body of [`clicks_on_an_edit_in_place_page_reach_neovim_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`], [`SL_HELPERS`] and [`CK_HELPERS`].
///
/// Open [`CK_DOC_FILE`] on line 3, run `:WolfEditInPlace` and read V; R0, move the pointer off the
/// page and then over it at [`ck_probe`], R0b. CK1: R1, M1, click `three`,
/// read C1, R1b, M2. CK2: move to line 71, R2, click the cell, read C2, M3. CK13: move to line
/// 71, R13, click its point, read C13. CK3: move to line 71, R3; press the first cell, settle,
/// move to the second, R3a; move to `here.`, release, R3b,
/// read C3, M4, then Escape. CK4: move to line 71, read C4a, R4; press at the first point, move
/// to the second and release; read C4b, R4b, M5. CK6: move to line 71, read C6a, R6; click the
/// link, read C6b, M6; hold Alt, click it again, M7, read C6c. Each step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `14` | Neovim did not answer a readback, as [`FR_HELPERS`]' `read_back` exits |
/// | `16` | a page script did not run, or answered no point to press at |
const CK_A_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome click smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $CK_DOC"
nvim_ex "call cursor(3, 1)"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
read_back "$CK_V" "[win_getid(), synIDattr(synIDtrans(hlID('Visual')), 'bg#')]" 14
page_script "$CK_R0"
hsend motion 1 1
sleep "$SETTLE"
hsend motion "$CK_PROBE_X" "$CK_PROBE_Y"
sleep "$SETTLE"
page_script "$CK_R0b"

# --- CK1: a word of a rendered paragraph ---------------------------------------
page_script "$CK_R1"
ck_at=$(ck_point ckA) || exit 16
echo "$CK_M1" >&2
ck_click "$ck_at"
read_back "$CK_C1" "[line('.'), col('.')]" 14
page_script "$CK_R1b"
echo "$CK_M2" >&2

# --- CK2: a cell of the rows ---------------------------------------------------
nvim_ex "call cursor(71, 1)"
sleep "$MOVE_SETTLE"
page_script "$CK_R2"
ck_at=$(ck_point ckA) || exit 16
ck_click "$ck_at"
read_back "$CK_C2" "[line('.'), col('.')]" 14
echo "$CK_M3" >&2

# --- CK13: a point in a row's indent -------------------------------------------
nvim_ex "call cursor(71, 1)"
sleep "$MOVE_SETTLE"
page_script "$CK_R13"
ck_at=$(ck_point ckA) || exit 16
ck_click "$ck_at"
read_back "$CK_C13" "[line('.'), col('.')]" 14

# --- CK3: a drag across the rows -----------------------------------------------
nvim_ex "call cursor(71, 1)"
sleep "$MOVE_SETTLE"
page_script "$CK_R3"
ck_from=$(ck_point ckA) || exit 16
ck_to=$(ck_point ckB) || exit 16
ck_off=$(ck_point ckC) || exit 16
hsend motion $ck_from
hsend press "$BTN_LEFT"
sleep "$SETTLE"
hsend motion $ck_to
sleep "$MOVE_SETTLE"
page_script "$CK_R3a"
hsend motion $ck_off
sleep "$SETTLE"
hsend release "$BTN_LEFT"
sleep "$MOVE_SETTLE"
page_script "$CK_R3b"
read_back "$CK_C3" "[visualmode(), line(\"'<\"), col(\"'<\"), line(\"'>\"), col(\"'>\")]" 14
echo "$CK_M4" >&2
wtype -k Escape
sleep "$SETTLE"

# --- CK4: a drag across rendered text ------------------------------------------
nvim_ex "call cursor(71, 1)"
sleep "$MOVE_SETTLE"
read_back "$CK_C4A" "[line('.'), col('.')]" 14
page_script "$CK_R4"
ck_from=$(ck_point ckA) || exit 16
ck_to=$(ck_point ckB) || exit 16
hsend motion $ck_from
hstep press "$BTN_LEFT"
hstep motion $ck_to
hsend release "$BTN_LEFT"
sleep "$MOVE_SETTLE"
read_back "$CK_C4B" "[line('.'), col('.')]" 14
page_script "$CK_R4b"
echo "$CK_M5" >&2

# --- CK6: the link, plain and with Alt -----------------------------------------
nvim_ex "call cursor(71, 1)"
sleep "$MOVE_SETTLE"
read_back "$CK_C6A" "[line('.'), col('.')]" 14
page_script "$CK_R6"
ck_link=$(ck_point ckA) || exit 16
ck_click "$ck_link"
sleep "$FR_PAGE_SETTLE"
read_back "$CK_C6B" "[line('.'), col('.')] + split(execute('messages'), nr2char(10))" 14
echo "$CK_M6" >&2
wtype -M alt -s 3000 -m alt &
ck_alt=$!
sleep 0.8
ck_click "$ck_link"
wait "$ck_alt"
echo "$CK_M7" >&2
read_back "$CK_C6C" "[line('.'), col('.')] + split(execute('messages'), nr2char(10))" 14

hsend quit
exit 0
"#;

/// **A press, drag and release over an edit-in-place page reach Neovim: a click on a word of
/// rendered text places the cursor in it and keeps its unit's top where it stood, a click on a
/// cell of the rows places the cursor at the cell, as a click left of the slot in its block's
/// indent places it at its row's first cell, a drag across the rows selects in Neovim and no page
/// text, a drag across rendered text selects page text and moves no cursor, and a link
/// is followed but with Alt held, which puts the cursor inside its source.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set, `Visual` seeded with [`CK_VISUAL_BG`]. [`CK_A_BODY`] walks
/// [`CK_DOC_FILE`] through its legs, the page answering [`CK_A_READINGS`] in turn and
/// [`CK_A_MARKERS`] splitting the cage log. Each leg sets its own start by keys. V reads
/// `[win_getid(), synIDattr(synIDtrans(hlID('Visual')), 'bg#')]`; C1, C2, C13, C4a, C4b and C6a
/// read `[line('.'), col('.')]`, C6b and C6c that and `:messages` a line each, and C3
/// `[visualmode(), line("'<"), col("'<"), line("'>"), col("'>")]`. A unit's or the slot's top is
/// in the viewport; "the refusal" is [`CK_LINK_REFUSAL`].
///
/// R3a paints `Visual` as the selection from row 0, column 2 to the cursor at row 2, column 8
/// does: row 0 from column 2, rows 1 and 2 from column 0, and row 2 to column 7, the cursor's
/// cell being the cursor's.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the units and lines; the run; V; the markers; one answer each, all V's | precondition |
/// | — | R0b's hover point lies [`ck_origin`] from [`ck_probe`] | premise |
/// | CK1 | C1 is line 73 at a column of `three`, 11 to 15 | discriminator |
/// | CK1 | R1b hides exactly `71-76` | discriminator |
/// | CK1 | R1b's slot top is R1's `71-76` top, within [`CK_TOLERANCE_PX`] | discriminator |
/// | — | R1's scroll is its target; R1b's slot and R1's `71-76` tops differ in the page | premise |
/// | — | R1b's scroll lies strictly inside its page's scroll range | premise |
/// | CK2 | C2 is `[74, 6]` | discriminator |
/// | — | R2's cell centre with its two coordinates swapped lies outside R2's cell | premise |
/// | CK13 | C13 is `[73, 1]` | discriminator |
/// | — | R13's slot stands at least its cell's width right of the content column | premise |
/// | CK3 | R3a paints `Visual` on rows 0 to 2 alone, as the scenario says | discriminator |
/// | CK3 | R3b's page selection is empty | discriminator |
/// | CK3 | C3 is `v`, 71, 3, 73, 9 | discriminator |
/// | CK4 | C4b is C4a; R4b hides `71-76`, selecting [`CK_DRAG_SELECTION`] | discriminator |
/// | CK6 | C6b's cursor is C6a's, and C6b holds the refusal once | discriminator |
/// | CK6 | C6c is in `Lima link`, line 69, 10 to 18, and holds the refusal once | discriminator |
/// | — | a press line of V's window between M6 and M7, each such reading `alt=true` | premise |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - CK1's premise rows check on every run that the click's scroll is the one that keeps the
///   unit's top: `3-8` rendered is shorter than its slot, so the keyboard's rule, which holds the
///   scroll, would move the clicked unit, and no clamp decides the scroll.
/// - Neovim pins the top line of a window whose cursor's unit fits it to the unit's first line,
///   so cell row 3 of `71-76` is line 74 and row 2 line 73; CK2's, CK13's and CK3's readbacks
///   check it.
/// - `71-76` is a paragraph after a paragraph, which Traditional indents on its first line, so
///   its slot starts right of the content column; CK13's premise row reads both edges.
#[test]
fn clicks_on_an_edit_in_place_page_reach_neovim_under_cage() {
    const SMOKE: &str = "clicks_on_an_edit_in_place_page_reach_neovim_under_cage";

    assert_ck_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    seed_smoke_highlights(
        &smoke_state_dir(&cwd),
        &format!("vim.api.nvim_set_hl(0, \"Visual\", {{ bg = \"{CK_VISUAL_BG}\" }})"),
    );
    write_ck_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_ck_a_unused.png");
    let read = |name: &str| runtime_dir.join(format!("wolf_gnome_ck_a_{name}.txt"));
    let [v_path, c1_path, c2_path, c13_path, c3_path, c4a_path, c4b_path, c6a_path, c6b_path, c6c_path] =
        [
            "v", "c1", "c2", "c13", "c3", "c4a", "c4b", "c6a", "c6b", "c6c",
        ]
        .map(read);
    let readbacks = [
        &v_path, &c1_path, &c2_path, &c13_path, &c3_path, &c4a_path, &c4b_path, &c6a_path,
        &c6b_path, &c6c_path,
    ];
    for path in readbacks {
        clear_evidence(path, SMOKE);
    }
    let scripts = write_ck_scripts(SMOKE, &runtime_dir, "a", &CK_A_READINGS);

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{CK_HELPERS}\n{CK_A_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("CK_DOC", CK_DOC_FILE)
        .env("CK_PROBE_X", ck_probe().0.to_string())
        .env("CK_PROBE_Y", ck_probe().1.to_string())
        .env("CK_V", &v_path)
        .env("CK_C1", &c1_path)
        .env("CK_C2", &c2_path)
        .env("CK_C13", &c13_path)
        .env("CK_C3", &c3_path)
        .env("CK_C4A", &c4a_path)
        .env("CK_C4B", &c4b_path)
        .env("CK_C6A", &c6a_path)
        .env("CK_C6B", &c6b_path)
        .env("CK_C6C", &c6c_path);
    for (label, path) in &scripts {
        cmd.env(format!("CK_{label}"), path);
    }
    for (n, marker) in CK_A_MARKERS.iter().enumerate() {
        cmd.env(format!("CK_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place click scenario");
    if status.code() != Some(GK_PAGE_SCRIPT_EXIT) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &readbacks,
        codes: CK_CODES,
    };
    evidence.require(&readbacks, "V to C6c");
    let texts = readbacks.map(|path| read_readback(path, SMOKE));
    let [v, c1, c2, c13, c3, c4a, c4b, c6a, c6b, c6c]: [Vec<&str>; 10] =
        texts.each_ref().map(|t| t.lines().collect());
    let win: Option<i64> = v.first().and_then(|w| w.parse().ok());
    let visual = v.get(1).and_then(|hex| fv_rgb(hex));
    let (Some(win), Some(visual)) = (win, visual) else {
        panic!(
            "{SMOKE}: precondition: V must hold a window handle and `Visual`'s background as \
             #rrggbb, one a line; V holds {v:?}"
        );
    };
    assert_eq!(
        v.get(1).copied(),
        Some(CK_VISUAL_BG),
        "{SMOKE}: precondition: `Visual`'s background must be the seeded {CK_VISUAL_BG}, which no \
         other group paints, so a run painting it is the selection's"
    );
    let log = SlLog::read(SMOKE, &runtime_dir, &CK_A_MARKERS);
    log.print(SMOKE);
    let mouse = ck_mouse_lines(SMOKE, &runtime_dir, &CK_A_MARKERS);
    eprintln!(
        "{SMOKE} readings: V {v:?}; C1 {c1:?}; C2 {c2:?}; C13 {c13:?}; C3 {c3:?}; C4a {c4a:?}; \
         C4b {c4b:?}; C6a {c6a:?}; C6b {c6b:?}; C6c {c6c:?}"
    );
    for (label, _) in CK_A_READINGS {
        let ran = CkAnswer::read(&log, SMOKE, label).win;
        assert_eq!(
            ran, win,
            "{SMOKE}: precondition: {label} must run in window {win}'s page, V's, in a lone pane"
        );
    }
    let [r0b, r1, r1b, r2, r13, r3a, r3b, r4b] =
        ["R0b", "R1", "R1b", "R2", "R13", "R3a", "R3b", "R4b"]
            .map(|label| CkAnswer::read(&log, SMOKE, label));
    assert_ck_origin(SMOKE, &r0b, "R0b");

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    let c1_at = ck_cursor(&c1);
    pt_check(
        &mut failures,
        "CK1",
        c1_at.is_some_and(|[line, col]| line == 73 && (11..16).contains(&col)),
        || {
            format!(
                "a click at the centre of `three` in the rendered paragraph 71-76 must put the \
                 cursor on its line 73, at a column of `three`, 11 to 15; C1 is {c1_at:?}, \
                 [line, column]. Line 3 means the click reached no cursor; another line or \
                 column, that it reached another position"
            )
        },
    );
    pt_check(
        &mut failures,
        "CK1",
        r1b.hidden() == Some(vec!["71-76"]),
        || {
            format!(
                "after the click, R1b must hide exactly 71-76, the clicked unit; it hides {:?}",
                r1b.hidden()
            )
        },
    );
    let before = r1.unit_view_top("71-76");
    let after = r1b.slot_view_top();
    pt_check(
        &mut failures,
        "CK1",
        before
            .zip(after)
            .is_some_and(|(before, after)| (after - before).abs() <= CK_TOLERANCE_PX),
        || {
            format!(
                "after the click, the slot's top in the viewport, {after:?}, must be 71-76's top \
                 there before it, {before:?}, within {CK_TOLERANCE_PX} px"
            )
        },
    );
    let mike_doc = r1.number(&["page", "tops", "71-76"]);
    let slot_doc = r1b.number(&["page", "slot", "top"]);
    pt_check(
        &mut failures,
        "CK1",
        r1.number(&["target"])
            .zip(r1.number(&["page", "scroll"]))
            .is_some_and(|(target, scroll)| (scroll - target).abs() <= CK_TOLERANCE_PX)
            && mike_doc
                .zip(slot_doc)
                .is_some_and(|(mike, slot)| (slot - mike).abs() > CK_TOLERANCE_PX),
        || {
            format!(
                "premise: R1's scroll must be its target, so no clamp set it, and R1b's slot \
                 top in the document, {slot_doc:?}, must differ from R1's 71-76 there, \
                 {mike_doc:?}, by more than {CK_TOLERANCE_PX} px, so a held scroll would move \
                 the unit. R1 is {}",
                r1.text()
            )
        },
    );
    let scroll = r1b.number(&["page", "scroll"]);
    let range = r1b
        .number(&["page", "height"])
        .zip(r1b.number(&["page", "viewport"]))
        .map(|(height, viewport)| height - viewport);
    pt_check(
        &mut failures,
        "CK1",
        scroll
            .zip(range)
            .is_some_and(|(scroll, range)| scroll > 0.0 && scroll < range),
        || {
            format!(
                "premise: R1b's scroll, {scroll:?}, must lie strictly between 0 and its document's \
                 height less its viewport, {range:?}, so no clamp decided where the unit stands"
            )
        },
    );

    let c2_at = ck_cursor(&c2);
    pt_check(&mut failures, "CK2", c2_at == Some([74, 6]), || {
        format!(
            "a click on the centre of cell(3, 5) of 71-76's rows must put the cursor on line 74, \
             column 6; C2 is {c2_at:?}, [line, column]. Line 71, column 1 means the click reached \
             no cursor; another cell, that the press went to another cell"
        )
    });
    let cell = |key: &str| r2.number(&["extra", "cell", key]);
    let swapped_outside = match (cell("left"), cell("top"), cell("width"), cell("height")) {
        (Some(left), Some(top), Some(width), Some(height)) => {
            let (x, y) = (left + width / 2.0, top + height / 2.0);
            !(left..left + width).contains(&y) || !(top..top + height).contains(&x)
        }
        _ => false,
    };
    pt_check(&mut failures, "CK2", swapped_outside, || {
        format!(
            "premise: R2's cell(3, 5) centre with x and y swapped must lie outside the cell, so a \
             swapped point lands elsewhere; R2 is {}",
            r2.text()
        )
    });

    let c13_at = ck_cursor(&c13);
    pt_check(&mut failures, "CK13", c13_at == Some([73, 1]), || {
        format!(
            "a click midway between the content column's left edge and 71-76's slot, at the \
             height of cell(2, 0), must put the cursor on row 2's line 73 at its first column, \
             [73, 1]; C13 is {c13_at:?}, [line, column], line 71, column 1 being the cursor \
             before the click"
        )
    });
    let indent = |k: &str| r13.number(&["extra", "indent", k]);
    let (column, slot, width) = (indent("0"), indent("1"), indent("2"));
    pt_check(
        &mut failures,
        "CK13",
        column
            .zip(slot)
            .zip(width)
            .is_some_and(|((column, slot), width)| width > 0.0 && slot - column >= width),
        || {
            format!(
                "premise: 71-76's slot must stand at least a cell right of the content column, \
                 so the point between them lies in its indent: the column's left edge reads \
                 {column:?}, the slot's {slot:?} and the cell's width {width:?}. R13 is {}",
                r13.text()
            )
        },
    );

    let painted = r3a.painted(&visual);
    let rows_ok = painted.as_ref().is_some_and(|rows| {
        rows.iter().map(|&(row, _, _)| row).collect::<Vec<_>>() == [0, 1, 2]
            && rows[0].1 == 2
            && rows[1].1 == 0
            && rows[2].1 == 0
            && rows[2].2 == 7
    });
    pt_check(&mut failures, "CK3", rows_ok, || {
        format!(
            "after a press on cell(0, 2) and a drag to cell(2, 8), before the release, rows 0 to \
             2 alone must paint `Visual`'s {visual}: row 0 from column 2, rows 1 and 2 from 0, \
             row 2 to column 7, Neovim leaving the cursor's cell to the cursor. As (row, first \
             column, last column), they paint {painted:?}. None painted means no press or drag \
             reached Neovim"
        )
    });
    pt_check(&mut failures, "CK3", r3b.selection() == Some(""), || {
        format!(
            "after the drag from the rows over `here.` and its release, R3b's page selection must \
             be empty; it is {:?}",
            r3b.selection()
        )
    });
    pt_check(
        &mut failures,
        "CK3",
        c3 == ["v", "71", "3", "73", "9"],
        || {
            format!(
                "after the drag and the release off the cells, C3 must be v, 71, 3, 73, 9: a \
                 charwise selection from line 71, column 3 to line 73, column 9, the last cell \
                 sent; it is {c3:?}"
            )
        },
    );

    pt_check(
        &mut failures,
        "CK4",
        ck_cursor(&c4a).is_some() && c4b == c4a,
        || {
            format!(
                "a drag across rendered text must move no cursor: C4b {c4b:?} must equal C4a \
                 {c4a:?}, [line, column]"
            )
        },
    );
    pt_check(
        &mut failures,
        "CK4",
        r4b.hidden() == Some(vec!["71-76"]) && r4b.selection() == Some(CK_DRAG_SELECTION),
        || {
            format!(
                "after the drag across `paragraph 31`, R4b must still hide exactly 71-76 and its \
                 page selection be {CK_DRAG_SELECTION:?}; it hides {:?} and its selection is \
                 {:?}",
                r4b.hidden(),
                r4b.selection()
            )
        },
    );

    let (c6a_at, c6b_at, c6c_at) = (ck_cursor(&c6a), ck_cursor(&c6b), ck_cursor(&c6c));
    let (plain, alt) = (ck_refusals(&c6b), ck_refusals(&c6c));
    pt_check(
        &mut failures,
        "CK6",
        c6a_at.is_some() && c6b_at == c6a_at && plain == 1,
        || {
            format!(
                "a plain click on the link must move no cursor and be refused once, as a link of \
                 an edit pane's page is: C6b's cursor {c6b_at:?} must equal C6a's {c6a_at:?}, and \
                 C6b holds the refusal {plain} times, not 1"
            )
        },
    );
    pt_check(
        &mut failures,
        "CK6",
        c6c_at.is_some_and(|[line, col]| line == 69 && (10..19).contains(&col)) && alt == 1,
        || {
            format!(
                "an Alt-click on the link must put the cursor on line 69 inside `Lima link`, \
                 columns 10 to 18, and follow nothing: C6c's cursor is {c6c_at:?}, and C6c holds \
                 the refusal {alt} times, not 1"
            )
        },
    );
    let alt_presses: Vec<&CkMouse> = mouse
        .iter()
        .filter(|line| line.win == Some(win) && line.action == "press" && line.seen == 6)
        .collect();
    pt_check(
        &mut failures,
        "CK6",
        !alt_presses.is_empty() && alt_presses.iter().all(|line| line.alt == "true"),
        || {
            format!(
                "premise: between M6 and M7, window {win}'s mouse log must hold a press line, \
                 each reading alt=true, so the Alt key reached the page; the press lines there \
                 are {alt_presses:?}"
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

// --- B: a pane not active, and a preview's page ------------------------------------------------

/// The readings [`CK_B_BODY`] has the page answer, in order, with what each script does.
const CK_B_READINGS: [(&str, &str); 4] = [
    ("B0", CK_HOVER_BODY),
    ("B0b", CK_SEEN_BODY),
    ("B1", CK_B1_BODY),
    ("B5", ""),
];

/// The markers [`CK_B_BODY`] writes to stderr, in order; each splits the cage log.
const CK_B_MARKERS: [&str; 3] = [
    "CK_B_M1_BEFORE_PREVIEW",
    "CK_B_M2_AFTER_PREVIEW",
    "CK_B_M3_AFTER_WORD",
];

/// The window readback of smoke B: the current window, then each window's id, cursor line and
/// cursor column on a line of its own.
const CK_WINDOWS: &str = "[win_getid()] + map(getwininfo(), {_, w -> printf('%d %d %d', \
     w.winid, getcurpos(w.winid)[1], getcurpos(w.winid)[2])})";

/// Body of [`a_click_activates_an_edit_in_place_pane_and_a_previews_page_asks_nothing_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`], [`SL_HELPERS`] and
/// [`CK_HELPERS`].
///
/// Open [`CK_DOC_FILE`] on line 1 and run `:WolfEditInPlace`; `:vsplit`, then `:WolfPreview` in the
/// new window; `<C-w>h`. B0, move the pointer off the page and then over the left page at
/// [`ck_probe`], B0b. B1 on the left page, read C0, M1. Click the right pane's page, read C7,
/// M2. Click B1's point, read C5, B5, M3. Each step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `14` | Neovim did not answer a readback, as [`FR_HELPERS`]' `read_back` exits |
/// | `16` | a page script did not run, or answered no point to press at |
const CK_B_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome click smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $CK_DOC"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "vsplit"
sleep "$FR_PAGE_SETTLE"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
chord_w h
sleep "$MOVE_SETTLE"
page_script "$CK_B0"
hsend motion 1 1
sleep "$SETTLE"
hsend motion "$CK_PROBE_X" "$CK_PROBE_Y"
sleep "$SETTLE"
page_script "$CK_B0b"
page_script "$CK_B1"
ck_word=$(ck_point ckA) || exit 16
read_back "$CK_C0" "$CK_WINDOWS" 14
echo "$CK_M1" >&2

# --- CK7: the preview's page ---------------------------------------------------
ck_click "$CK_PREVIEW_X $CK_PREVIEW_Y"
read_back "$CK_C7" "$CK_WINDOWS" 14
echo "$CK_M2" >&2

# --- CK5: the edit pane that is not active -------------------------------------
ck_click "$ck_word"
read_back "$CK_C5" "[win_getid(), line('.')]" 14
page_script "$CK_B5"
echo "$CK_M3" >&2

hsend quit
exit 0
"#;

/// The windows of a [`CK_WINDOWS`] readback: the current one, and each window as `[id, line,
/// column]`, sorted.
type CkWindows = (i64, Vec<[i64; 3]>);

/// Parses a [`CK_WINDOWS`] readback's lines into [`CkWindows`], `None` when they hold none.
fn ck_windows(lines: &[&str]) -> Option<CkWindows> {
    let current = lines.first()?.parse().ok()?;
    let mut windows = lines[1..]
        .iter()
        .map(|line| {
            let fields: Vec<i64> = line
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            <[i64; 3]>::try_from(fields).ok()
        })
        .collect::<Option<Vec<_>>>()?;
    windows.sort_unstable();
    Some((current, windows))
}

/// **A click on the page of an edit pane that is not active makes it active and places its
/// cursor, and a click on a preview's page asks it nothing and moves no cursor.**
///
/// ## The scenario
///
/// One launch at the default font, with `ACTIVE_RANGE_LOG_ENV` and [`SMOKE_PAGE_SCRIPT_ENV`]
/// set. [`CK_B_BODY`] opens [`CK_DOC_FILE`] in place, splits it, makes the right window a
/// preview, and moves back to the left, the page answering [`CK_B_READINGS`] and
/// [`CK_B_MARKERS`] splitting the cage log. C0 and C7 are [`CK_WINDOWS`] readbacks, the left
/// window being C0's current one and the preview's its other; C5 reads
/// `[win_getid(), line('.')]`. The preview's page is clicked at the pane area's three-quarter
/// column and middle row, the left page at B1's point, the centre of `paragraph` in
/// `Filler paragraph 02.`, line 11.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the unit table; the run; the readbacks; the markers; one answer each | precondition |
/// | — | C0 holds two windows, its current one among them; B1 ran in the current one's | premise |
/// | — | B0b's hover point lies [`ck_origin`] from [`ck_probe`] | premise |
/// | CK7 | C7's windows and cursors are C0's | discriminator |
/// | CK7 | no mouse line of the whole cage log names the preview's window | discriminator |
/// | CK5 | C5 is the left window at line 11; B5 is its page's, hiding `11-12` | discriminator |
/// | CK5 | B5's cursor is filled, as the focused pane's | discriminator |
/// | — | a press line of the left window between M2 and M3 | premise |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - `:vsplit` opens the new pane to the right of the current one, as
///   `edit_in_place_page_pointer_and_cursor_under_cage` measures, and in the same mode, so the
///   left page edits in place. Neovim's window order is not the screen's, so the preview's window
///   is C0's window other than the current one, and the premise row checks there are two.
/// - The pane's mouse log writes a line for each event a pane hands core, so a preview's page
///   that asked would name its window; CK5's premise row checks that the log is written.
#[test]
fn a_click_activates_an_edit_in_place_pane_and_a_previews_page_asks_nothing_under_cage() {
    const SMOKE: &str =
        "a_click_activates_an_edit_in_place_pane_and_a_previews_page_asks_nothing_under_cage";

    assert_ck_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_ck_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_ck_b_unused.png");
    let read = |name: &str| runtime_dir.join(format!("wolf_gnome_ck_b_{name}.txt"));
    let [c0_path, c7_path, c5_path] = ["c0", "c7", "c5"].map(read);
    let readbacks = [&c0_path, &c7_path, &c5_path];
    for path in readbacks {
        clear_evidence(path, SMOKE);
    }
    let scripts = write_ck_scripts(SMOKE, &runtime_dir, "b", &CK_B_READINGS);

    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    let preview_x = pixel_target(area_x + area_w * 3.0 / 4.0, "the preview's page x");
    let preview_y = pixel_target(area_y + area_h / 2.0, "the preview's page y");

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{CK_HELPERS}\n{CK_B_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("CK_DOC", CK_DOC_FILE)
        .env("CK_WINDOWS", CK_WINDOWS)
        .env("CK_PROBE_X", ck_probe().0.to_string())
        .env("CK_PROBE_Y", ck_probe().1.to_string())
        .env("CK_PREVIEW_X", preview_x.to_string())
        .env("CK_PREVIEW_Y", preview_y.to_string())
        .env("CK_C0", &c0_path)
        .env("CK_C7", &c7_path)
        .env("CK_C5", &c5_path);
    for (label, path) in &scripts {
        cmd.env(format!("CK_{label}"), path);
    }
    for (n, marker) in CK_B_MARKERS.iter().enumerate() {
        cmd.env(format!("CK_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place click scenario");
    if status.code() != Some(GK_PAGE_SCRIPT_EXIT) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &readbacks,
        codes: CK_CODES,
    };
    evidence.require(&readbacks, "C0 to C5");
    assert_inside_extents(
        SMOKE,
        "the preview's page point",
        (preview_x, preview_y),
        read_output_extents(&cwd, SMOKE),
    );
    let texts = readbacks.map(|path| read_readback(path, SMOKE));
    let [c0, c7, c5]: [Vec<&str>; 3] = texts.each_ref().map(|t| t.lines().collect());
    let log = SlLog::read(SMOKE, &runtime_dir, &CK_B_MARKERS);
    log.print(SMOKE);
    let mouse = ck_mouse_lines(SMOKE, &runtime_dir, &CK_B_MARKERS);
    eprintln!("{SMOKE} readings: C0 {c0:?}; C7 {c7:?}; C5 {c5:?}");
    let Some((left, before)) = ck_windows(&c0) else {
        panic!(
            "{SMOKE}: precondition: C0 must hold the current window and each window; it is {c0:?}"
        );
    };
    let after = ck_windows(&c7);
    let [b0b, b1, b5] = ["B0b", "B1", "B5"].map(|label| CkAnswer::read(&log, SMOKE, label));

    let ids: Vec<i64> = before.iter().map(|w| w[0]).collect();
    let others: Vec<i64> = ids.iter().copied().filter(|&id| id != left).collect();
    let [preview] = others[..] else {
        panic!(
            "{SMOKE}: premise: C0 must hold two windows, the current one {left} among them, the \
             other being the preview's; it holds {ids:?}"
        );
    };
    assert_eq!(
        b1.win, left,
        "{SMOKE}: premise: B1 must run in the page of C0's current window, the left"
    );
    assert_ck_origin(SMOKE, &b0b, "B0b");

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    let after_windows = after.as_ref().map(|(_, windows)| windows);
    pt_check(&mut failures, "CK7", after_windows == Some(&before), || {
        format!(
            "a click on the preview's page must move no window's cursor: C7's windows, as \
                 [id, line, column], are {after_windows:?}, and C0's {before:?}"
        )
    });
    let asked: Vec<&CkMouse> = mouse
        .iter()
        .filter(|line| line.win == Some(preview))
        .collect();
    pt_check(&mut failures, "CK7", asked.is_empty(), || {
        format!(
            "no mouse line may name the preview's window {preview}, whose page asks nothing; \
             these do: {asked:?}"
        )
    });

    pt_check(
        &mut failures,
        "CK5",
        c5 == [left.to_string(), "11".to_owned()]
            && b5.win == left
            && b5.hidden() == Some(vec!["11-12"]),
        || {
            format!(
                "a click on `paragraph` of the left page, the preview active, must make the left \
                 window {left} current at line 11 and its page hide exactly 11-12: C5 is {c5:?}, \
                 [window, line], and B5 ran in window {}, hiding {:?}",
                b5.win,
                b5.hidden()
            )
        },
    );
    pt_check(&mut failures, "CK5", b5.cursor_is_filled(), || {
        format!(
            "after the click the left pane is focused, so B5's cursor must be filled, border none \
             and a background other than {CK_TRANSPARENT}; B5 is {}",
            b5.text()
        )
    });
    let pressed = mouse
        .iter()
        .filter(|line| line.win == Some(left) && line.action == "press" && line.seen == 2)
        .count();
    pt_check(&mut failures, "CK5", pressed > 0, || {
        format!(
            "premise: between M2 and M3 the mouse log must hold a press line of the left window \
             {left}, so CK7's absence of the preview's is not that of the log; it holds {pressed}"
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

//! The page font scale smokes: a font size step draws a page in Traditional or Modern, a
//! preview's and an edit-in-place pane's, at its tab's font scale at once, with its content
//! column the editor's capped columns wide on the screen at every scale; a page loaded after a
//! step is at the scale, a page in Manuscript at a scale of 1, and another tab's page as it was
//! (`specs/preview.md#font-size`). In an edit-in-place pane the block being edited is drawn at
//! the scale, the pane's grid takes the columns that fit its slot as drawn, a press lands on the
//! cell drawn under it, and the completion popup opens under its cell.
//!
//! Every scenario follows [`POINTER_PREAMBLE`] and `font_size.rs`'s `FC_HELPERS`, and reads its
//! pages through the test-only page-script action as `edit_in_place_view.rs`'s [`SL_HELPERS`]
//! runs it: each reading is a page script's JSON answer on a [`SL_SCRIPT_PREFIX`] line of the
//! cage log. The scenarios declare no exit band and take the preamble's and the shared helpers'
//! codes, `14` for a readback Neovim never wrote and `16` for a page script that did not run or
//! answered no point to press at. Nothing is captured or OCRed, and no fixture's name or text
//! carries a value a smoke asserts.
//!
//! ## Premises about the components
//!
//! - Each CSS pixel of a page is drawn as `devicePixelRatio` of its view's pixels, which under
//!   `cage`'s unscaled output is the view's zoom level. So a page's CSS point is the output pixel
//!   of its view's origin plus the point times the reading's `devicePixelRatio`: in a WebKitGTK
//!   view under `cage` at a zoom level of 1.25, `devicePixelRatio` read 1.25 and a box fixed at
//!   CSS 200, 150 was drawn from view pixel 250, 188.
//! - A page's view spans its pane's width from the pane area's left edge
//!   (`preview_theme_pane_area`), so a CSS x times `devicePixelRatio` is pane-local.

use std::collections::HashMap;
use std::ffi::OsString;

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::editor_inset::{column_cap, grid_rect, GridRect, EDITOR_PADDING_PX, MAX_GRID_COLS};
use wolf_gnome::page_presentation::{ACTIVE_RANGE_LOG_ENV, MENU_LOG_PREFIX, PAGE_READING_JS};

use super::close_window::plant_two_file_tabs;
use super::edit_in_place_click::CK_HELPERS;
use super::edit_in_place_frames::{FR_HELPERS, FR_PAGE_SETTLE, FR_TOLERANCE_PX};
use super::edit_in_place_menu::{parse_em_line, MenuLine, EM_TOLERANCE_PX};
use super::edit_in_place_view::{SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{tab_bar_y, two_tab_x, Evidence};
use super::font_size::{
    fc_command, fc_run, FcFiles, FC6_PAGE_POLLS, FC6_STYLE_TOLERANCE_PX, FC_STEP_PT,
};
use super::open_folder::canonical;
use super::preview_appearance::preview_theme_pane_area;
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::terminal::DRAWER_BAND_STRIP_EXTRA_PX;
use super::*;

/// How far a reading's `devicePixelRatio` may lie from the scale it is drawn at: the engine
/// keeps it as a 32-bit float, which holds 1.25 and 1 exactly.
const GZ_RATIO_TOLERANCE: f64 = 1e-6;

/// How far the content column's width on the screen may lie from the capped columns', in px:
/// WebKit lays a box out in 1/64 CSS px, which the view draws at the zoom level.
const GZ_WIDTH_TOLERANCE_PX: f64 = 0.1;

/// How far a page's edge on the screen may lie from the grid rect's, in px: the grid rect floors
/// its centring offset, where the page centres its column by auto margins.
const GZ_EDGE_TOLERANCE_PX: f64 = 1.0;

/// How far GZ3's slot row's height on the screen may lie from the launch's times the scale, in
/// px: a 64th of a CSS px at each reading, drawn at its zoom.
const GZ_ROW_TOLERANCE_PX: f64 = 0.05;

/// How far GZ3's drawn cursor may lie from its cell's left edge, in CSS px.
const GZ_CURSOR_TOLERANCE_PX: f64 = 0.5;

/// The computed font size and line height of a paragraph of Traditional's body text
/// (`specs/markdown-stylesheet.md#baseline-grid`), which no font size step changes.
const GZ_TRADITIONAL_TEXT: (&str, &str) = ("16px", "24px");

/// The shell helpers every scenario here uses, after `FC_HELPERS`, [`FR_HELPERS`] and
/// [`SL_HELPERS`].
///
/// `gz_read <file>` runs the page script `<file>` until the reading it answers, the JSON after
/// its `"gz":` key, holds a reading and differs from the last answer's, or `GZ_POLLS` have run,
/// so a reading after a step is the page's once the step has reached it.
const GZ_HELPERS: &str = r#"
GZ_PAGE_SETTLE=3.0
GZ_THEME_SETTLE=4.0
GZ_MENU_SETTLE=2.0

if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome page font scale smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

gz_reading() {
    grep -F -- "$SL_PREFIX" "$SL_LOG" | tail -n 1 | sed -n 's/^.*"gz"://p'
}

gz_read() {
    _gz_prev=$(gz_reading)
    _gz_n=0
    while [ "$_gz_n" -lt "$GZ_POLLS" ]; do
        page_script "$1"
        _gz_now=$(gz_reading)
        if [ -n "$_gz_now" ] && [ "$_gz_now" != "null}" ] && [ "$_gz_now" != "$_gz_prev" ]; then
            break
        fi
        _gz_n=$((_gz_n + 1))
    done
}
"#;

/// What this module's exit codes mean, for failure messages.
const GZ_CODES: &str = "Exit 14: Neovim never wrote a readback, which the cage log names by its \
     file. Exit 16: a page script did not run: gdbus is not on PATH, its Activate of the \
     page-script action exited non-zero, or the app logged no further answer line; or the last \
     answer gave no point to press at.";

/// `pt` as a number of points, for a `WOLF_FONT_PT` string of this module's.
fn gz_pt(pt: &str) -> f64 {
    pt.parse()
        .unwrap_or_else(|e| panic!("the launch size {pt:?} must parse as points: {e}"))
}

/// The environment every scenario here gives the page-script helpers and `gz_read`.
fn gz_env(rt: &Path) -> [(&'static str, OsString); 7] {
    [
        (SMOKE_PAGE_SCRIPT_ENV, "1".into()),
        ("SL_APP_ID", TM_APP_ID.into()),
        ("SL_APP_PATH", TM_APP_PATH.into()),
        ("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION.into()),
        ("SL_PREFIX", SL_SCRIPT_PREFIX.into()),
        ("SL_LOG", rt.join(CAGE_LOG_NAME).into()),
        ("GZ_POLLS", FC6_PAGE_POLLS.into()),
    ]
}

/// Writes `template` with its `@LABEL@` set to each of `labels` as a script under `files`, and
/// answers each label with its path.
fn gz_scripts(
    smoke: &str,
    files: &FcFiles<'_>,
    template: &str,
    labels: &[&'static str],
) -> Vec<(&'static str, PathBuf)> {
    labels
        .iter()
        .map(|&label| {
            let path = files.fresh(&format!("{label}.js"), smoke);
            std::fs::write(&path, template.replace("@LABEL@", label)).unwrap_or_else(|e| {
                panic!(
                    "{smoke}: failed to write the script {}: {e}",
                    path.display()
                )
            });
            (label, path)
        })
        .collect()
}

/// The script that runs the scenario `body` after every helper it uses, which [`fc_command`]
/// puts after [`POINTER_PREAMBLE`] and `FC_HELPERS`.
fn gz_body(body: &str) -> String {
    format!("{FR_HELPERS}\n{SL_HELPERS}\n{CK_HELPERS}\n{GZ_HELPERS}\n{body}")
}

/// One page-script answer: the window whose page ran it, its label and its `gz` reading.
struct GzAnswer {
    /// The `win=` field.
    win: i64,
    /// The script's label.
    label: String,
    /// The answer's `gz` reading, `null` when the page had none to give.
    gz: Value,
}

/// Every page-script answer of `smoke`'s cage log in `rt`, in order, each printed on a
/// `<smoke> readings:` line. A line of a script that failed or found no page is printed and
/// left out.
fn gz_answers(smoke: &str, rt: &Path) -> Vec<GzAnswer> {
    let path = rt.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{smoke}: could not read the cage log {}: {e}",
            path.display()
        )
    });
    let mut answers = Vec::new();
    for line in log.lines() {
        let Some(body) = line.strip_prefix(SL_SCRIPT_PREFIX) else {
            continue;
        };
        eprintln!("{smoke} readings: {body}");
        let Some((head, raw)) = body.split_once(" answer=") else {
            continue;
        };
        let win = head
            .strip_prefix("win=")
            .and_then(|win| win.parse().ok())
            .unwrap_or_else(|| panic!("{smoke}: the page-script line {line:?} names no window"));
        let value: Value = serde_json::from_str(raw)
            .unwrap_or_else(|e| panic!("{smoke}: the answer of {line:?} is no JSON: {e}"));
        let label = value["label"]
            .as_str()
            .unwrap_or_else(|| panic!("{smoke}: the answer of {line:?} has no label"))
            .to_owned();
        answers.push(GzAnswer {
            win,
            label,
            gz: value["gz"].clone(),
        });
    }
    answers
}

/// The last answer labelled `label` that holds a reading. Panics as a precondition when none
/// does.
fn gz_last<'a>(smoke: &str, answers: &'a [GzAnswer], label: &str) -> &'a GzAnswer {
    answers
        .iter()
        .rev()
        .find(|answer| answer.label == label && !answer.gz.is_null())
        .unwrap_or_else(|| {
            panic!(
                "{smoke}: precondition: the cage log must hold an answer labelled {label} with a \
                 reading; the page answered none, so it showed no page of the document there"
            )
        })
}

/// `value` as a number, `NaN` when it is none, so that every comparison with it fails.
fn gz_num(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

/// `value`, a CSS length such as `"16px"`, as its number of px, `NaN` when it is none.
fn gz_px(value: &Value) -> f64 {
    value
        .as_str()
        .and_then(|v| v.strip_suffix("px"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(f64::NAN)
}

/// The units a GZ3 reading's page hides, `None` when it names none.
fn gz_hidden(r: &Value) -> Option<Vec<&str>> {
    r["page"]["hidden"]
        .as_array()
        .map(|units| units.iter().filter_map(Value::as_str).collect())
}

/// The output's size less the pane area's corner, as `(width, height)`.
fn gz_area() -> (f64, f64) {
    let (_, _, area_w, area_h) = preview_theme_pane_area();
    (area_w, area_h)
}

/// The grid rect of a lone pane at `pt` points with no tab bar, pane-local, under the column
/// cap: the pane area's width, and its height less the command line's strip, as `font_size.rs`
/// derives a lone pane.
fn gz_grid_rect(pt: f64) -> GridRect {
    let cell = cell_metrics_at(pt);
    let (area_w, area_h) = gz_area();
    let pane_h = area_h - (cell.cell_h + DRAWER_BAND_STRIP_EXTRA_PX);
    grid_rect(
        area_w,
        pane_h,
        smoke_strip_layout(&cell).height,
        EDITOR_PADDING_PX,
        column_cap(false, cell.cell_w),
    )
}

/// Whether the column cap binds a lone pane at `pt` points: its capped columns and paddings are
/// narrower than the pane area.
fn gz_cap_binds(pt: f64) -> bool {
    let capped = f64::from(MAX_GRID_COLS) * cell_metrics_at(pt).cell_w + 2.0 * EDITOR_PADDING_PX;
    capped < gz_area().0
}

// --- GZ1: a preview's page in each theme -----------------------------------------------------

/// GZ1's Markdown file. Nothing is OCRed off its page, so its name and text carry no term.
const GZ1_DOC_FILE: &str = "gzdoc.md";

/// GZ1's document: a heading and two paragraphs, the second over several lines of source.
const GZ1_DOC_BODY: &str = "# Scale heading\n\nA paragraph to show at a scale.\n\nA second \
     paragraph, which runs\nover several lines of source\nand wraps in the page.";

/// GZ1's launch size, as `WOLF_FONT_PT` takes it. Two steps up is 10 points, a scale of 1.25.
const GZ1_LAUNCH_PT: &str = "8";

/// The steps up of each run of `Ctrl+=`s in GZ1's and GZ2's bodies.
const GZ1_STEPS: f64 = 2.0;

/// GZ1's readings, in the order [`GZ1_BODY`] takes them.
const GZ1_READINGS: [&str; 7] = ["R1", "R2", "R3", "R4", "R5", "R6", "R7"];

/// The script every GZ1 reading runs, before `@LABEL@` is filled in. Its `gz` is `null` until
/// the page holds a paragraph, then the page's `devicePixelRatio` and `innerWidth`, its first
/// paragraph's computed `fontSize`, `lineHeight` and `fontFamily`, the content column's left edge
/// and width in the viewport, the root's less its computed side paddings, the root's
/// `scrollWidth` and `clientWidth`, and the body's computed `fontSize`.
const GZ1_SCRIPT: &str = r#"(function () {
  var p = document.querySelector('p');
  var gz = null;
  if (p) {
    var html = document.documentElement;
    var root = getComputedStyle(html);
    var box = html.getBoundingClientRect();
    var left = box.left + parseFloat(root.paddingLeft);
    var right = box.right - parseFloat(root.paddingRight);
    var text = getComputedStyle(p);
    gz = { dpr: devicePixelRatio, innerWidth: innerWidth, font: text.fontSize,
      line: text.lineHeight, family: text.fontFamily, left: left, width: right - left,
      scrollWidth: html.scrollWidth, clientWidth: html.clientWidth, body: getComputedStyle(document.body).fontSize };
  }
  return JSON.stringify({ label: '@LABEL@', gz: gz });
})()"#;

/// Body of [`pages_are_drawn_at_their_tabs_font_scale_under_cage`]: open [`GZ1_DOC_FILE`], step
/// up twice, `:WolfPreview` and R1; `Ctrl+0` and R2; step up twice and R3; `Ctrl+0` and R4;
/// `:WolfPreviewThemeModern` and R5; step up twice and R6; `:WolfPreviewThemeManuscript` and R7.
const GZ1_BODY: &str = r#"
fc_ex "e $GZ_DOC"
fc_chord equal
fc_chord equal
fc_ex WolfPreview
sleep "$GZ_PAGE_SETTLE"
gz_read "$GZ_R1"
fc_chord 0
gz_read "$GZ_R2"
fc_chord equal
fc_chord equal
gz_read "$GZ_R3"
fc_chord 0
gz_read "$GZ_R4"
fc_ex WolfPreviewThemeModern
sleep "$GZ_THEME_SETTLE"
gz_read "$GZ_R5"
fc_chord equal
fc_chord equal
gz_read "$GZ_R6"
fc_ex WolfPreviewThemeManuscript
sleep "$GZ_THEME_SETTLE"
gz_read "$GZ_R7"
hsend quit
exit 0
"#;

/// **GZ1. A preview's page in Traditional or Modern is drawn at its tab's font scale, from the
/// first paint of a page loaded after a step and at once on an open one, with its content column
/// the capped columns wide on the screen at each scale; a page in Manuscript is drawn at 1.**
///
/// One pane launched at [`GZ1_LAUNCH_PT`] points, [`GZ1_BODY`] its scenario. Each reading is
/// [`GZ1_SCRIPT`]'s. "The column on the screen" is a reading's content column, its left edge and
/// width times its `devicePixelRatio`, pane-local as the module's premises say; "the column at
/// `pt`" is [`MAX_GRID_COLS`] cells of `cell_metrics_at(pt)` wide within
/// [`GZ_WIDTH_TOLERANCE_PX`], starting at the grid rect's left edge at `pt` within
/// [`GZ_EDGE_TOLERANCE_PX`].
///
/// Preconditions panic first; the rest are collected and the test fails at the end listing each
/// failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the cap binds at both sizes; the scenario ran; each reading holds a page; R5 and R6 read one paragraph font family and R4 another, so the theme changed | precondition |
/// | — | every reading's `scrollWidth` is at most its `clientWidth` | premise |
/// | — | R1 to R4 read [`GZ_TRADITIONAL_TEXT`], and R6 R5's text | premise |
/// | GZ1a | R1, a page first loaded after the steps, reads a `devicePixelRatio` of the scale | discriminator |
/// | GZ1b | R1 and R3 draw the column at the stepped size | discriminator |
/// | GZ1c | R2 and R4, after each `Ctrl+0`, read 1 and draw the column at the launch size | discriminator |
/// | GZ1d | R3, an open page after the steps, reads the scale | discriminator |
/// | GZ1e | R6, a Modern page after the steps, reads the scale and draws the column at the stepped size | discriminator |
/// | GZ1f | R7, Manuscript at the stepped size, reads 1 and its body text is the stepped cell's size | discriminator |
///
/// Reading a failure: the scale's `devicePixelRatio` with a column too wide by it means the page
/// is zoomed under a root style that is not over the zoom; 1 with the right column means the page
/// is not zoomed. A GZ1a alone means a page loaded after a step misses the zoom an open one takes.
#[test]
fn pages_are_drawn_at_their_tabs_font_scale_under_cage() {
    const SMOKE: &str = "pages_are_drawn_at_their_tabs_font_scale_under_cage";

    let launch = gz_pt(GZ1_LAUNCH_PT);
    let stepped = launch + GZ1_STEPS * FC_STEP_PT;
    let scale = stepped / launch;
    for pt in [launch, stepped] {
        assert!(
            gz_cap_binds(pt),
            "{SMOKE}: precondition: the column cap must bind a lone pane at {pt} points, or the \
             column's width tells no capped column from the pane's"
        );
    }

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(GZ1_DOC_FILE, GZ1_DOC_BODY)]);
    let files = FcFiles {
        dir: rt,
        tag: "gz1",
    };
    let scripts = gz_scripts(SMOKE, &files, GZ1_SCRIPT, &GZ1_READINGS);
    let out_png = rt.join("wolf_gnome_gz1_unused.png");

    let mut cmd = fc_command(&gz_body(GZ1_BODY), &cwd, &runtime_dir, &out_png);
    cmd.envs(gz_env(rt))
        .env("WOLF_FONT_PT", GZ1_LAUNCH_PT)
        .env("GZ_DOC", GZ1_DOC_FILE);
    for (label, path) in &scripts {
        cmd.env(format!("GZ_{label}"), path);
    }
    fc_run(SMOKE, cmd, rt, &out_png);

    let answers = gz_answers(SMOKE, rt);
    let read: HashMap<&str, &Value> = GZ1_READINGS
        .iter()
        .map(|&label| (label, &gz_last(SMOKE, &answers, label).gz))
        .collect();
    let column = |pt: f64| {
        (
            gz_grid_rect(pt).x,
            f64::from(MAX_GRID_COLS) * cell_metrics_at(pt).cell_w,
        )
    };
    let drawn = |r: &Value| {
        let dpr = gz_num(&r["dpr"]);
        (gz_num(&r["left"]) * dpr, gz_num(&r["width"]) * dpr)
    };
    eprintln!(
        "GZ1 readings: launch {launch} pt, stepped {stepped} pt, scale {scale}; the column (x, w) \
         at each {:?} {:?}; drawn R1 to R7 {:?}",
        column(launch),
        column(stepped),
        GZ1_READINGS.map(|label| drawn(read[label]))
    );

    let family = |label: &str| read[label]["family"].as_str();
    assert!(
        family("R5").is_some() && family("R6") == family("R5") && family("R4") != family("R5"),
        "{SMOKE}: precondition: R5 and R6, in Modern, must read one paragraph font family and R4, \
         in Traditional, another, or nothing shows the theme command took; they read {:?}, {:?} \
         and {:?}",
        family("R5"),
        family("R6"),
        family("R4")
    );

    let mut failures = Vec::new();
    let ratio =
        |label: &str, want: f64| (gz_num(&read[label]["dpr"]) - want).abs() <= GZ_RATIO_TOLERANCE;
    let on_column = |label: &str, pt: f64| {
        let (x, w) = drawn(read[label]);
        let (want_x, want_w) = column(pt);
        (w - want_w).abs() <= GZ_WIDTH_TOLERANCE_PX && (x - want_x).abs() <= GZ_EDGE_TOLERANCE_PX
    };
    let text = |label: &str| format!("{label} {}", read[label]);

    let overflowing: Vec<String> = GZ1_READINGS
        .iter()
        .filter(|&&label| gz_num(&read[label]["scrollWidth"]) > gz_num(&read[label]["clientWidth"]))
        .map(|&label| text(label))
        .collect();
    pt_check(&mut failures, "premise", overflowing.is_empty(), || {
        format!(
            "every page's root must scroll no wider than it is, scrollWidth at most clientWidth, \
             or the page gains a horizontal scrollbar; these do not: {overflowing:?}"
        )
    });
    let traditional = |label: &str| {
        read[label]["font"].as_str() == Some(GZ_TRADITIONAL_TEXT.0)
            && read[label]["line"].as_str() == Some(GZ_TRADITIONAL_TEXT.1)
    };
    pt_check(
        &mut failures,
        "premise",
        ["R1", "R2", "R3", "R4"].into_iter().all(traditional)
            && read["R6"]["font"] == read["R5"]["font"]
            && read["R6"]["line"] == read["R5"]["line"],
        || {
            format!(
                "a step must restyle no Traditional or Modern text, which the zoom alone draws \
                 larger: R1 to R4 must read {GZ_TRADITIONAL_TEXT:?} as font size and line height, \
                 and R6 R5's. They read {} and {}",
                ["R1", "R2", "R3", "R4"].map(text).join("; "),
                ["R5", "R6"].map(text).join("; ")
            )
        },
    );

    pt_check(&mut failures, "GZ1a", ratio("R1", scale), || {
        format!(
            "a Traditional page first loaded at {stepped} points, a scale of {scale} over the \
             launch's {launch}, must read a devicePixelRatio of {scale} within \
             {GZ_RATIO_TOLERANCE}; it reads {}",
            text("R1")
        )
    });
    pt_check(
        &mut failures,
        "GZ1b",
        on_column("R1", stepped) && on_column("R3", stepped),
        || {
            format!(
                "at {stepped} points the column on the screen must start at x {} and be {} px \
                 wide, the grid rect's capped columns; drawn, R1 is (x, w) {:?} and R3 {:?}, and \
                 the column at {launch} points is {:?}",
                column(stepped).0,
                column(stepped).1,
                drawn(read["R1"]),
                drawn(read["R3"]),
                column(launch)
            )
        },
    );
    pt_check(
        &mut failures,
        "GZ1c",
        ratio("R2", 1.0) && ratio("R4", 1.0) && on_column("R2", launch) && on_column("R4", launch),
        || {
            format!(
                "after Ctrl+0, back at {launch} points, the page must read a devicePixelRatio of 1 \
                 and draw the column at (x, w) {:?}; drawn, R2 is {:?} and R4 {:?}, of {} and {}",
                column(launch),
                drawn(read["R2"]),
                drawn(read["R4"]),
                text("R2"),
                text("R4")
            )
        },
    );
    pt_check(&mut failures, "GZ1d", ratio("R3", scale), || {
        format!(
            "an open Traditional page stepped to {stepped} points must read a devicePixelRatio \
             of {scale}; it reads {}",
            text("R3")
        )
    });
    pt_check(
        &mut failures,
        "GZ1e",
        ratio("R6", scale) && on_column("R6", stepped),
        || {
            format!(
                "a Modern page stepped to {stepped} points must read a devicePixelRatio of \
                 {scale} and draw the column at (x, w) {:?}; drawn it is {:?}, of {}",
                column(stepped),
                drawn(read["R6"]),
                text("R6")
            )
        },
    );
    let cell = cell_metrics_at(stepped);
    pt_check(
        &mut failures,
        "GZ1f",
        ratio("R7", 1.0)
            && (gz_px(&read["R7"]["body"]) - cell.size_px).abs() <= FC6_STYLE_TOLERANCE_PX,
        || {
            format!(
                "a Manuscript page at {stepped} points must read a devicePixelRatio of 1, its \
                 text at the editor's cells and never scaled again, and a body font size of the \
                 cell's {} px within {FC6_STYLE_TOLERANCE_PX}; it reads {}",
                cell.size_px,
                text("R7")
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed.\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// --- GZ2: another tab's page -----------------------------------------------------------------

/// GZ2's first tab's file, selected at launch.
const GZ2_FILE_A: &str = "gztaba.md";

/// GZ2's second tab's file.
const GZ2_FILE_B: &str = "gztabb.md";

/// The headings of GZ2's two files, by which a reading tells its tab's page.
const GZ2_HEADINGS: [&str; 2] = ["Scale tab one", "Scale tab two"];

/// GZ2's launch size, as [`GZ1_LAUNCH_PT`].
const GZ2_LAUNCH_PT: &str = "8";

/// GZ2's readings, in the order [`GZ2_BODY`] takes them.
const GZ2_READINGS: [&str; 4] = ["T1a", "T2a", "T1b", "T2b"];

/// The script every GZ2 reading runs, before `@LABEL@` is filled in: the page's
/// `devicePixelRatio` and its first heading's text, `null` while it has none.
const GZ2_SCRIPT: &str = r#"(function () {
  var h = document.querySelector('h1');
  var gz = h ? { dpr: devicePixelRatio, heading: h.textContent.trim() } : null;
  return JSON.stringify({ label: '@LABEL@', gz: gz });
})()"#;

/// Body of [`a_step_leaves_another_tabs_page_at_its_scale_under_cage`]: `:WolfPreview` in tab 1
/// and T1a; tab 2, `:WolfPreview` and T2a; tab 1, two steps up and T1b; tab 2 and T2b.
const GZ2_BODY: &str = r#"
sleep "$RESTORE_SETTLE"
sleep "$TABS_BAR_SETTLE"
fc_ex WolfPreview
sleep "$GZ_PAGE_SETTLE"
gz_read "$GZ_T1a"
click_tab "$TAB1_X" "$TAB_Y"
sleep "$FC_STEP_SETTLE"
fc_ex WolfPreview
sleep "$GZ_PAGE_SETTLE"
gz_read "$GZ_T2a"
click_tab "$TAB0_X" "$TAB_Y"
sleep "$FC_STEP_SETTLE"
fc_chord equal
fc_chord equal
gz_read "$GZ_T1b"
click_tab "$TAB1_X" "$TAB_Y"
sleep "$FC_STEP_SETTLE"
gz_read "$GZ_T2b"
hsend quit
exit 0
"#;

/// **GZ2. A step draws its own tab's page at the new scale and leaves another tab's at its
/// own.**
///
/// The planted window restores two tabs on a file each, under `native`, at [`GZ2_LAUNCH_PT`]
/// points, and [`GZ2_BODY`] previews each. Each reading is [`GZ2_SCRIPT`]'s, which the page of
/// the selected tab's active pane runs.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; T1a and T1b show tab 1's heading, T2a and T2b tab 2's | precondition |
/// | — | T1a and T2a read a `devicePixelRatio` of 1, and T1b one of the scale | precondition |
/// | GZ2a | T2b reads 1 | discriminator |
#[test]
fn a_step_leaves_another_tabs_page_at_its_scale_under_cage() {
    const SMOKE: &str = "a_step_leaves_another_tabs_page_at_its_scale_under_cage";

    let launch = gz_pt(GZ2_LAUNCH_PT);
    let scale = (launch + GZ1_STEPS * FC_STEP_PT) / launch;
    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    let project = canonical(SMOKE, &cwd);
    let [one, two] = GZ2_HEADINGS.map(|heading| format!("# {heading}"));
    plant_two_file_tabs(
        SMOKE,
        &cwd,
        &project,
        [(GZ2_FILE_A, one.as_str()), (GZ2_FILE_B, two.as_str())],
    );
    let files = FcFiles {
        dir: rt,
        tag: "gz2",
    };
    let scripts = gz_scripts(SMOKE, &files, GZ2_SCRIPT, &GZ2_READINGS);
    let out_png = rt.join("wolf_gnome_gz2_unused.png");
    let (tab0_x, tab1_x, tab_y) = (two_tab_x(0), two_tab_x(1), tab_bar_y());

    let mut cmd = fc_command(&gz_body(GZ2_BODY), &cwd, &runtime_dir, &out_png);
    cmd.envs(gz_env(rt))
        .env(
            "WOLF_CONFIG_DIR",
            titlebar_pinned_config_dir(&cwd, GTK_TITLEBAR_NATIVE),
        )
        .env("WOLF_FONT_PT", GZ2_LAUNCH_PT)
        .env("TAB0_X", tab0_x.to_string())
        .env("TAB1_X", tab1_x.to_string())
        .env("TAB_Y", tab_y.to_string());
    for (label, path) in &scripts {
        cmd.env(format!("GZ_{label}"), path);
    }
    fc_run(SMOKE, cmd, rt, &out_png);
    let extents = read_output_extents(rt, SMOKE);
    for (label, point) in [
        ("tab 1's entry", (tab0_x, tab_y)),
        ("tab 2's entry", (tab1_x, tab_y)),
    ] {
        assert_inside_extents(SMOKE, label, point, extents);
    }

    let answers = gz_answers(SMOKE, rt);
    let [t1a, t2a, t1b, t2b] = GZ2_READINGS.map(|label| &gz_last(SMOKE, &answers, label).gz);
    let dpr = |r: &Value| gz_num(&r["dpr"]);
    eprintln!(
        "GZ2 readings: scale {scale}; T1a {t1a}, T2a {t2a}, T1b {t1b}, T2b {t2b}; \
         devicePixelRatio {:?}",
        [t1a, t2a, t1b, t2b].map(dpr)
    );

    let shows = |r: &Value, tab: usize| {
        r["heading"]
            .as_str()
            .is_some_and(|heading| heading.contains(GZ2_HEADINGS[tab]))
    };
    assert!(
        shows(t1a, 0) && shows(t1b, 0) && shows(t2a, 1) && shows(t2b, 1),
        "{SMOKE}: precondition: T1a and T1b must be tab 1's page, headed {:?}, and T2a and T2b \
         tab 2's, headed {:?}, or a reading is another tab's than its label says; they are \
         {t1a}, {t1b}, {t2a} and {t2b}",
        GZ2_HEADINGS[0],
        GZ2_HEADINGS[1]
    );
    let near = |r: &Value, want: f64| (dpr(r) - want).abs() <= GZ_RATIO_TOLERANCE;
    assert!(
        near(t1a, 1.0) && near(t2a, 1.0) && near(t1b, scale),
        "{SMOKE}: precondition: both pages must read a devicePixelRatio of 1 at the launch size, \
         and tab 1's {scale} after its steps, or nothing here can tell a tab's step from \
         another's; T1a, T2a and T1b read {}, {} and {}",
        dpr(t1a),
        dpr(t2a),
        dpr(t1b)
    );
    assert!(
        near(t2b, 1.0),
        "{SMOKE}: GZ2a: tab 2's page, selected after tab 1's steps to a scale of {scale}, must \
         read a devicePixelRatio of 1, its own tab's scale; it reads {}",
        dpr(t2b)
    );
}

// --- GZ3: an edit-in-place page ----------------------------------------------------------------

/// GZ3's Markdown file. Its name carries no asserted term.
const GZ3_DOC_FILE: &str = "gzedit.md";

/// The first line of GZ3's paragraph block, the unit being edited.
const GZ3_BLOCK_LINE: i64 = 3;

/// GZ3's block's unit as a reading names it: its five lines and the blank line after them.
const GZ3_BLOCK_UNIT: &str = "3-8";

/// Where GZ3 puts the cursor before Edit in Place: line 4, column 4.
const GZ3_CURSOR: (i64, i64) = (GZ3_BLOCK_LINE + 1, 4);

/// The line and column GZ3 presses at: the block's fourth line, the cell of column 5 counted
/// from 0, which is column 6.
const GZ3_PRESS: (i64, i64) = (GZ3_BLOCK_LINE + 3, 6);

/// GZ3's launch size, as `WOLF_FONT_PT` takes it, and the steps up it takes: 20 points, a scale
/// of 1.25.
const GZ3_LAUNCH_PT: &str = "16";

/// The steps up GZ3 takes, each a `Ctrl+=`.
const GZ3_STEPS: usize = 4;

/// The lines of [`GZ3_DOC_FILE`]: a heading, the block of five short lines on
/// [`GZ3_BLOCK_LINE`], then twenty one-line fillers, each paragraph followed by a blank line.
/// No line is 40 characters long, so none wraps at either size.
fn gz3_lines() -> Vec<String> {
    let mut lines = vec!["# Edit heading".to_owned(), String::new()];
    lines.extend(
        ["one", "two", "three", "four", "five"]
            .iter()
            .map(|n| format!("kilo line {n}")),
    );
    lines.push(String::new());
    for k in 1..=20 {
        lines.extend([format!("Filler paragraph {k:02}."), String::new()]);
    }
    lines
}

/// Panics as a premise of `smoke` unless [`gz3_lines`]' second unit is [`GZ3_BLOCK_UNIT`] and
/// no line is 40 characters long.
fn assert_gz3_doc(smoke: &str) {
    let body: String = gz3_lines().iter().map(|line| format!("{line}\n")).collect();
    let units: Vec<String> = unit_table(&body)
        .iter()
        .map(|unit| format!("{}-{}", unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        units.get(1).map(String::as_str),
        Some(GZ3_BLOCK_UNIT),
        "{smoke}: premise: {GZ3_DOC_FILE}'s second unit must be the block the assertions name; \
         its units are {units:?}"
    );
    assert!(
        gz3_lines().iter().all(|line| line.chars().count() < 40),
        "{smoke}: premise: every line of {GZ3_DOC_FILE} must be under 40 characters, so none \
         wraps at either size"
    );
}

/// GZ3's readings of the page, R0 before the steps and R1 after them.
const GZ3_READINGS: [&str; 2] = ["R0", "R1"];

/// The script R0 and R1 run, before `@LABEL@` is filled in: `null` until the page logic and a
/// slot row stand, then the page's `devicePixelRatio`, `slot()`, `metrics()`, the content
/// column's right edge in the viewport, the root's right less its computed `paddingRight`, the
/// first slot row's height and computed `fontSize`, and `page`, `PAGE_READING_JS`'s reading.
const GZ3_SCRIPT: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var row = document.querySelector('.wolf-slot .wolf-row');
  var gz = null;
  if (logic && row) {
    var html = document.documentElement;
    gz = { dpr: devicePixelRatio, slot: logic.slot(), metrics: logic.metrics(),
      right: html.getBoundingClientRect().right - parseFloat(getComputedStyle(html).paddingRight),
      rowHeight: row.getBoundingClientRect().height, rowFont: getComputedStyle(row).fontSize,
      page: JSON.parse(@READING@) };
  }
  return JSON.stringify({ label: '@LABEL@', gz: gz });
})()"#;

/// The script P runs, before its fields are filled in: `@OX@` and `@OY@`, the view's origin in
/// the output, here, and `@ROW@` by the scenario, which alone knows the window's top line. It
/// answers the page's `devicePixelRatio`, `cell(@ROW@, 5)` and, as `gzAt`, that cell's centre
/// as an output pixel, the origin plus the centre times `devicePixelRatio`.
const GZ3_PRESS_SCRIPT: &str = r#"(function () {
  var logic = window.__wolfInPlace;
  var c = logic ? logic.cell(@ROW@, 5) : null;
  var at = c ? [Math.round(@OX@ + (c.left + c.width / 2) * devicePixelRatio),
    Math.round(@OY@ + (c.top + c.height / 2) * devicePixelRatio)] : null;
  return JSON.stringify({ label: 'P', gz: { dpr: devicePixelRatio, cell: c, gzAt: at } });
})()"#;

/// Body of [`an_edit_in_place_page_follows_a_step_under_cage`]: set
/// `completeopt=menuone,noinsert`, open [`GZ3_DOC_FILE`] at [`GZ3_CURSOR`] and run
/// `:WolfEditInPlace`; R0 and W0. Step up [`GZ3_STEPS`] times, then settle; R1 and W1. Write P
/// for the window's row of [`GZ3_PRESS`]'s line, run it and press at its point; C1. Then `A`, a
/// space and Ctrl+N, and the menu's settle. W0 and W1 read `[line('w0'), line('.'), col('.'),
/// winwidth(0)]`, C1 `[line('.'), col('.')]`.
const GZ3_BODY: &str = r#"
nvim_ex "set completeopt=menuone,noinsert"
nvim_ex "e $GZ_DOC"
nvim_ex "call cursor($GZ_CURSOR_LINE, $GZ_CURSOR_COL)"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
gz_read "$GZ_R0"
read_back "$GZ_W0" "[line('w0'), line('.'), col('.'), winwidth(0)]" 14
gz_n=0
while [ "$gz_n" -lt "$GZ_STEPS" ]; do
    fc_chord equal
    gz_n=$((gz_n + 1))
done
sleep "$FR_PAGE_SETTLE"
gz_read "$GZ_R1"
wtype -k Escape
read_back "$GZ_W1" "[line('w0'), line('.'), col('.'), winwidth(0)]" 14
gz_top=$(head -n 1 "$GZ_W1")
sed -e "s/@ROW@/$((GZ_PRESS_LINE - gz_top))/" "$GZ_P_TEMPLATE" > "$GZ_P"
page_script "$GZ_P"
gz_at=$(ck_point gzAt) || exit 16
ck_click "$gz_at"
read_back "$GZ_C1" "[line('.'), col('.')]" 14
wtype -- A
wtype -k space
wtype -M ctrl -k n -m ctrl
sleep "$GZ_MENU_SETTLE"
hsend quit
exit 0
"#;

/// **GZ3. After a step, the block being edited in place is drawn at the new scale, the pane's
/// grid takes the columns that fit its slot as drawn, a press on a cell lands on its character,
/// and the completion popup opens under its cell.**
///
/// One pane launched at [`GZ3_LAUNCH_PT`] points, with `ACTIVE_RANGE_LOG_ENV` and the page-script
/// action set, [`GZ3_BODY`] its scenario. R0 and R1 are [`GZ3_SCRIPT`]'s readings and P
/// [`GZ3_PRESS_SCRIPT`]'s; W0, W1 and C1 are the readbacks the body names. The view's origin is
/// the pane area's corner moved down by the strip at the stepped size. "Right" is a reading's
/// content column's right edge and "width" its `metrics()` cell width, both CSS px. The menu
/// line read is the last of a popup placed by its page's answer, which `MENU_LOG_PREFIX` writes.
///
/// Preconditions panic first; the rest are collected and the test fails at the end listing each
/// failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the cap binds at neither size; the scenario ran; R0, R1 and P ran in one window; R0 reads 1, its slot hides the block's unit, and W0's `winwidth` is its `metrics().columns` | precondition |
/// | GZ3a | R1 reads the scale, and its first slot row has R0's font size and, on the screen, R0's height times the scale | discriminator |
/// | GZ3b | W1's `winwidth` is R1's columns `n`, `n` widths fit between the slot's left and right and `n + 1` do not, and right on the screen is the grid rect's right edge | discriminator |
/// | GZ3c | W1's `winwidth` is below W0's | discriminator |
/// | — | R1's slot hides R0's unit, W1's line and column are W0's, and R1's drawn cursor stands at its column's cell | premise |
/// | GZ3d | C1 is [`GZ3_PRESS`] | discriminator |
/// | — | the menu line's reading's cursor lies inside the view on the screen, and its answer's left and top are that cursor's | premise |
/// | GZ3e | the menu line is placed at the view's origin plus the cursor's bottom-left times P's `devicePixelRatio` | discriminator |
///
/// Reading a failure: a GZ3b whose right edge on the screen is short of the grid rect's by the
/// padding over the zoom means the style's padding is not over the zoom; a GZ3c with GZ3a passing
/// means the page drew the scale but the grid never followed it; a GZ3e placed at the page's CSS
/// point means the popup's box is not converted by the zoom.
///
/// ## Premises
///
/// - Neovim pins the top line of a window whose cursor's unit fits it to the unit's first line,
///   so P's row is [`GZ3_PRESS`]'s line less W1's top line; C1 reads it.
/// - Ctrl+N after a space, with `completeopt=menuone,noinsert`, anchors the menu to the cursor's
///   own cell, as `edit_in_place_menu.rs` measures; its premise row checks it here on every run.
#[test]
fn an_edit_in_place_page_follows_a_step_under_cage() {
    const SMOKE: &str = "an_edit_in_place_page_follows_a_step_under_cage";

    assert_gz3_doc(SMOKE);
    let launch = gz_pt(GZ3_LAUNCH_PT);
    let stepped = launch + GZ3_STEPS as f64 * FC_STEP_PT;
    let scale = stepped / launch;
    for pt in [launch, stepped] {
        assert!(
            !gz_cap_binds(pt),
            "{SMOKE}: precondition: the column cap must bind no lone pane at {pt} points, so the \
             content column's right edge is the pane's grid rect's"
        );
    }
    let rect = gz_grid_rect(stepped);
    let grid_right = rect.x + rect.w;
    let (area_x, area_y, _, _) = preview_theme_pane_area();
    let origin = (
        area_x,
        area_y + smoke_strip_layout(&cell_metrics_at(stepped)).height,
    );

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    let body = gz3_lines().join("\n");
    // The writer ends the file in a newline of its own, so the body gives it none.
    write_relaunch_fixtures(SMOKE, &cwd, &[(GZ3_DOC_FILE, body.trim_end_matches('\n'))]);
    let files = FcFiles {
        dir: rt,
        tag: "gz3",
    };
    let template = GZ3_SCRIPT.replace("@READING@", PAGE_READING_JS);
    let scripts = gz_scripts(SMOKE, &files, &template, &GZ3_READINGS);
    let press_template = files.fresh("p_template.js", SMOKE);
    std::fs::write(
        &press_template,
        GZ3_PRESS_SCRIPT
            .replace("@OX@", &origin.0.to_string())
            .replace("@OY@", &origin.1.to_string()),
    )
    .unwrap_or_else(|e| panic!("{SMOKE}: failed to write {}: {e}", press_template.display()));
    let press = files.fresh("p.js", SMOKE);
    let [w0_path, w1_path, c1_path] = ["w0.txt", "w1.txt", "c1.txt"].map(|n| files.fresh(n, SMOKE));
    let out_png = rt.join("wolf_gnome_gz3_unused.png");

    let mut cmd = fc_command(&gz_body(GZ3_BODY), &cwd, &runtime_dir, &out_png);
    cmd.envs(gz_env(rt))
        .env(ACTIVE_RANGE_LOG_ENV, "1")
        .env("WOLF_FONT_PT", GZ3_LAUNCH_PT)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("GZ_DOC", GZ3_DOC_FILE)
        .env("GZ_CURSOR_LINE", GZ3_CURSOR.0.to_string())
        .env("GZ_CURSOR_COL", GZ3_CURSOR.1.to_string())
        .env("GZ_STEPS", GZ3_STEPS.to_string())
        .env("GZ_PRESS_LINE", GZ3_PRESS.0.to_string())
        .env("GZ_P_TEMPLATE", &press_template)
        .env("GZ_P", &press)
        .env("GZ_W0", &w0_path)
        .env("GZ_W1", &w1_path)
        .env("GZ_C1", &c1_path);
    for (label, path) in &scripts {
        cmd.env(format!("GZ_{label}"), path);
    }
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("{SMOKE}: failed to spawn `cage` for the scenario: {e}"));
    if !matches!(status.code(), Some(14 | 16)) {
        assert_pointer_scenario_succeeded(SMOKE, status, rt, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let readbacks = [&w0_path, &w1_path, &c1_path];
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &readbacks,
        codes: GZ_CODES,
    };
    evidence.require(&readbacks, "W0 to C1");
    let [w0, w1] = [&w0_path, &w1_path].map(|path| read_ints(path, 4, SMOKE));
    let c1 = read_ints(&c1_path, 2, SMOKE);
    let answers = gz_answers(SMOKE, rt);
    let ran = ["R0", "R1", "P"].map(|label| gz_last(SMOKE, &answers, label));
    assert!(
        ran.iter().all(|answer| answer.win == ran[0].win),
        "{SMOKE}: precondition: R0, R1 and P must run in one window's page, the lone pane's; \
         they ran in windows {:?}",
        ran.map(|answer| answer.win)
    );
    let [r0, r1, p] = ran.map(|answer| &answer.gz);
    let menu: Vec<MenuLine> = std::fs::read_to_string(rt.join(CAGE_LOG_NAME))
        .unwrap_or_else(|e| panic!("{SMOKE}: could not read the cage log: {e}"))
        .lines()
        .filter(|line| line.starts_with(MENU_LOG_PREFIX))
        .map(|line| {
            parse_em_line(line).unwrap_or_else(|why| {
                panic!("{SMOKE}: the menu line {line:?} does not parse: {why}")
            })
        })
        .collect();
    for line in &menu {
        eprintln!("{SMOKE} readings: a menu line {}", line.text);
    }
    let dpr = |r: &Value| gz_num(&r["dpr"]);
    let height = |r: &Value| gz_num(&r["rowHeight"]) * dpr(r);
    eprintln!(
        "GZ3 readings: scale {scale}; grid rect right {grid_right}; view origin {origin:?}; W0 \
         {w0:?}, W1 {w1:?}, C1 {c1:?}; row height on the screen R0 {} R1 {}; R0 {r0}; R1 {r1}; \
         P {p}",
        height(r0),
        height(r1)
    );
    let near = |a: f64, b: f64, tolerance: f64| (a - b).abs() <= tolerance;
    assert!(
        near(dpr(r0), 1.0, GZ_RATIO_TOLERANCE)
            && gz_hidden(r0) == Some(vec![GZ3_BLOCK_UNIT])
            && w0[3] as f64 == gz_num(&r0["metrics"]["columns"]),
        "{SMOKE}: precondition: at the launch size R0 must read a devicePixelRatio of 1 and hide \
         {GZ3_BLOCK_UNIT}, its slot the block's, and W0's winwidth, {}, must be its \
         metrics().columns; R0 is {r0}",
        w0[3]
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    pt_check(
        &mut failures,
        "GZ3a",
        near(dpr(r1), scale, GZ_RATIO_TOLERANCE)
            && r1["rowFont"] == r0["rowFont"]
            && near(height(r1), height(r0) * scale, GZ_ROW_TOLERANCE_PX),
        || {
            format!(
                "after the steps to {stepped} points the page must read a devicePixelRatio of \
                 {scale}, and its first slot row keep R0's font size {} and be drawn {} px high, \
                 R0's {} times {scale}, within {GZ_ROW_TOLERANCE_PX}; R1 reads {}, font size {} \
                 and {} px on the screen",
                r0["rowFont"],
                height(r0) * scale,
                height(r0),
                dpr(r1),
                r1["rowFont"],
                height(r1)
            )
        },
    );

    let columns = gz_num(&r1["metrics"]["columns"]);
    let width = gz_num(&r1["metrics"]["width"]);
    let right = gz_num(&r1["right"]);
    let span = right - gz_num(&r1["slot"]["left"]);
    pt_check(
        &mut failures,
        "GZ3b",
        w1[3] as f64 == columns
            && columns * width <= span + FR_TOLERANCE_PX
            && span < (columns + 1.0) * width - FR_TOLERANCE_PX
            && near(right * dpr(r1), grid_right, GZ_EDGE_TOLERANCE_PX),
        || {
            format!(
                "after the steps W1's winwidth, {}, must be R1's metrics().columns, {columns}, \
                 which must fit the slot as drawn: {columns} cells of {width} CSS px within the \
                 {span} px from the slot's left to the content column's right, and one more not; \
                 and that right edge, {right} CSS px, drawn at {} must be the grid rect's right \
                 edge {grid_right} within {GZ_EDGE_TOLERANCE_PX} px",
                w1[3],
                right * dpr(r1)
            )
        },
    );
    pt_check(&mut failures, "GZ3c", w1[3] < w0[3], || {
        format!(
            "the steps must resize the pane's grid to the fewer columns its slot fits as drawn: \
             W1's winwidth is {} and W0's {}",
            w1[3], w0[3]
        )
    });

    let cursor_left = gz_num(&r1["page"]["cursor"]["left"]);
    let want_left = gz_num(&r1["slot"]["left"]) + (w1[2] - 1) as f64 * width;
    pt_check(
        &mut failures,
        "premise",
        gz_hidden(r1) == gz_hidden(r0)
            && w1[1..3] == w0[1..3]
            && near(cursor_left, want_left, GZ_CURSOR_TOLERANCE_PX),
        || {
            format!(
                "the steps must leave the block being edited, R1 hiding {:?} as R0 {:?}, and the \
                 cursor on its character: W1's line and column {:?} W0's {:?}, and R1's drawn \
                 cursor at {cursor_left} CSS px, its cell's {want_left} within \
                 {GZ_CURSOR_TOLERANCE_PX}",
                gz_hidden(r1),
                gz_hidden(r0),
                &w1[1..3],
                &w0[1..3]
            )
        },
    );

    pt_check(&mut failures, "GZ3d", (c1[0], c1[1]) == GZ3_PRESS, || {
        format!(
            "a press at the centre of the cell P answers, drawn at P's devicePixelRatio {}, \
                 must put the cursor on {GZ3_PRESS:?}; C1 is {c1:?}, [line, column]. W1's {:?} \
                 means the press reached no cursor; another cell, that the press's point was \
                 read at another scale than the page draws. P is {p}",
            dpr(p),
            &w1[1..3]
        )
    });

    let ratio = dpr(p);
    let opened = menu.iter().rev().find(|line| line.of_page());
    let in_view = opened.is_some_and(|line| {
        let (Some((_, _, _, h)), Some(top), Some(tall)) =
            (line.view, line.cursor("top"), line.cursor("height"))
        else {
            return false;
        };
        top >= 0.0 && (top + tall) * ratio <= h
    });
    let anchored = opened.is_some_and(|line| {
        let same = |a: Option<f64>, b: Option<f64>| {
            a.zip(b).is_some_and(|(a, b)| near(a, b, EM_TOLERANCE_PX))
        };
        same(line.answer("left"), line.cursor("left"))
            && same(line.answer("top"), line.cursor("top"))
    });
    let text = || opened.map_or_else(|| "none".to_owned(), |line| line.text.clone());
    pt_check(&mut failures, "premise", in_view && anchored, || {
        format!(
            "the last menu line placed by the page must have its reading's cursor inside the \
             view, drawn at {ratio}, and its answer's left and top at that cursor's within \
             {EM_TOLERANCE_PX} px, the menu anchored to the cursor's cell; it is {}",
            text()
        )
    });
    let want = opened.and_then(|line| {
        let (x, y, _, _) = line.view?;
        Some((
            x + line.cursor("left")? * ratio,
            y + (line.cursor("top")? + line.cursor("height")?) * ratio,
        ))
    });
    let placed = want.zip(opened).is_some_and(|((x, y), line)| {
        near(line.placed.0, x, EM_TOLERANCE_PX) && near(line.placed.1, y, EM_TOLERANCE_PX)
    });
    pt_check(&mut failures, "GZ3e", placed, || {
        format!(
            "the popup must be placed under its cell as drawn, the view's origin plus the \
             cursor's bottom-left times {ratio}, {want:?}, within {EM_TOLERANCE_PX} px; the line \
             is {}",
            text()
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        rt.join(CAGE_LOG_NAME).display(),
        failures.join("\n")
    );
}

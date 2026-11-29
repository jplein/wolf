//! A preview of a hostile document: none of the document's script runs, its stylesheet file is
//! refused, its scripted navigation and its meta refresh leave the pane on its document, and the
//! app's own scroll report still runs on it (specs/preview-trust.md).
//!
//! Every observable is raw pixels of one capture, and the scroll the frozen window state saved.
//! Nothing is OCRed, so no fixture name can satisfy an assertion, and the fixture has no
//! `RELAUNCH_FIXTURE_NAMES` row.

use super::extras::{saved_preview_scroll, Evidence, EXTRAS_HELPERS};
use super::pointer::SCROLL_AXIS_VALUE;
use super::preview::{colour_extent, preview_theme_pane_area, PREVIEW_DARK_BG};
use super::*;

/// The hostile Markdown source the smoke previews in place. Its name carries no asserted term.
const PT_FILE: &str = "ptsrc.md";

/// The page the document's scripted navigation and meta refresh both aim at.
const PT_AWAY_FILE: &str = "ptaway.html";

/// The stylesheet file the document links.
const PT_STYLE_FILE: &str = "ptstyle.css";

/// The colour the document's script and its handler attribute paint, as `#ff00ff`.
const PT_SCRIPT_COLOUR: Rgb8 = (0xff, 0x00, 0xff);

/// The colour the linked stylesheet paints, as `#00ffff`.
const PT_STYLE_COLOUR: Rgb8 = (0x00, 0xff, 0xff);

/// The colour [`PT_AWAY_FILE`]'s body is, as `#00ff00`.
const PT_AWAY_COLOUR: Rgb8 = (0x00, 0xff, 0x00);

/// The JavaScript that paints a box of [`PT_SCRIPT_COLOUR`] at the top of the body, through the
/// CSSOM, which no style policy restricts.
///
/// A box rather than the whole page, so the page's own [`PREVIEW_DARK_BG`] still spans the pane
/// around it and PT3 judges the navigation alone.
const PT_PAINT_JS: &str = "var d = document.createElement('div'); d.style.height = '96px'; \
     d.style.background = '#ff00ff'; document.body.prepend(d);";

/// How many one-line paragraphs follow the hostile blocks: a page several viewports tall, so
/// [`PT_WHEEL_DETENTS`] scroll it well inside [`PT_SCROLL_RANGE`].
const PT_PARAGRAPHS: usize = 80;

/// The body of [`PT_FILE`]: the box the linked stylesheet paints, first in the document so it
/// stays in view below the boxes the script prepends; an inline script and a handler attribute
/// that paint; a script that navigates away after 200 ms; a meta refresh away after 1 s; the
/// stylesheet link; then [`PT_PARAGRAPHS`] paragraphs.
fn pt_body() -> String {
    let mut body = format!(
        "<div class=\"ptbox\"></div>\n\n\
         # Trust\n\n\
         <script>{PT_PAINT_JS}</script>\n\n\
         <img src=\"ptmissing.png\" onerror=\"{PT_PAINT_JS}\">\n\n\
         <script>setTimeout(function () {{ location.href = '{PT_AWAY_FILE}'; }}, 200);</script>\n\n\
         <meta http-equiv=\"refresh\" content=\"1;url={PT_AWAY_FILE}\">\n\n\
         <link rel=\"stylesheet\" href=\"{PT_STYLE_FILE}\">"
    );
    for n in 1..=PT_PARAGRAPHS {
        body.push_str(&format!(
            "\n\nParagraph {n:02} of the trust fixture, on one line."
        ));
    }
    body
}

/// The page the navigations aim at: a body of [`PT_AWAY_COLOUR`] alone.
const PT_AWAY_BODY: &str = "<!doctype html><html><body style=\"background:#00ff00\"></body></html>";

/// The stylesheet: a box of [`PT_STYLE_COLOUR`] where the document puts its `ptbox` element.
const PT_STYLE_BODY: &str = ".ptbox { height: 96px; background: #00ffff; }";

/// How many wheel detents the probe over the page sends, as `preview_margins.rs` sends.
const PT_WHEEL_DETENTS: usize = 10;

/// The range the saved scroll must fall in: off both ends, so a page the wheel never reached,
/// or whose scroll report never ran, which saves 0 or nothing, is told apart from one it
/// scrolled, as in `preview_margins.rs`.
const PT_SCROLL_RANGE: std::ops::RangeInclusive<f64> = 0.05..=0.95;

/// How many pixels of a colour a row or a column must carry for [`colour_extent`] to count it.
///
/// An acceptance criterion: each painted box is 96 rows and several hundred columns, the
/// away page fills the pane, and a stray coincidence of one of these pure colours would have
/// to line up this many pixels in one line.
const PT_EXTENT_MIN_RUN_PX: usize = 48;

/// How far the dark extent's left edge may sit from the pane's: antialiasing at the edge.
const PT_LEFT_EDGE_TOLERANCE_PX: usize = 2;

/// How far the dark extent's right edge may sit from the pane's: a WebKit scrollbar, as in
/// `preview_margins.rs`.
const PT_RIGHT_EDGE_TOLERANCE_PX: usize = 16;

/// What each of [`PT_BODY`]'s exit codes means, for failure messages.
const PT_CODES: &str = "Exit 156: Neovim did not answer after the wheel, so keys went to the \
     web view. 157: no wolf.sqlite after the quit.";

/// Body of [`hostile_preview_runs_no_script_and_keeps_its_document_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// Preview [`PT_FILE`] in place, wait past both navigations, park the pointer and capture A.
/// Then wheel [`PT_WHEEL_DETENTS`] detents over the page, read Neovim's buffer name back, end
/// the app with the prelude's `quit_app` and freeze the state.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `156` | Neovim did not answer after the wheel |
/// | `157` | no `wolf.sqlite` to freeze after the quit |
const PT_BODY: &str = r#"
# A cold preview open, then past the 200 ms scripted navigation and the 1 s meta refresh.
PREVIEW_SETTLE=3.0
# The wheel's scroll, smooth or not, and the page's report of it; see PS_BODY.
SCROLL_SETTLE=2.0

# --- A: the hostile preview, in place -----------------------------------------
nvim_ex "e $PT_SOURCE"
nvim_ex "WolfPreview"
sleep "$PREVIEW_SETTLE"
hsend motion 1 1
sleep "$SETTLE"
grim "$OUT_PNG"

# --- The wheel over the page, then the quit -----------------------------------
hsend motion "$PT_PROBE_X" "$PT_PROBE_Y"
sleep "$SETTLE"
detents=0
while [ "$detents" -lt "$PT_DETENTS" ]; do
    hstep axis "$PT_AXIS_VALUE" 1
    detents=$((detents + 1))
done
sleep "$SCROLL_SETTLE"
wtype -- ":call writefile([bufname('%')], '$PT_READ')"
wtype -k Return
wait_file "$PT_READ" || exit 156
quit_app "wolf-gnome preview trust smoke"
freeze_or_exit "$PT_STATE" 157

hsend quit
exit 0
"#;

/// The pane below its strip, down to the rows the theme smoke's bands stop at, in absolute
/// output pixels: where each extent is searched.
fn pt_below_strip(area: (f64, f64, f64, f64)) -> SampleRect {
    let (x, y, w, _) = area;
    let strip_h = smoke_strip_layout(&cell_metrics_for_smoke()).height;
    let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
    SampleRect {
        x0: pixel_index(x, "the pane's first column"),
        x1: pixel_index(x + w, "the pane's last column"),
        y0: pixel_index((y + strip_h).ceil() + 1.0, "the first row below the strip"),
        y1: pixel_index(
            output_h - BAND_BOTTOM_CLEARANCE_PX,
            "the last row above the cmdline strip",
        ),
    }
}

/// What one extent search found, for the collected failures.
fn pt_extent_text(extent: Option<SampleRect>) -> String {
    extent.map_or_else(|| "no extent at all".to_owned(), |e| format!("{e:?}"))
}

/// Records `failure` under `id` unless `holds`.
fn pt_check(failures: &mut Vec<String>, id: &str, holds: bool, failure: impl FnOnce() -> String) {
    if !holds {
        failures.push(format!("{id}: {}", failure()));
    }
}

/// Whether `extent` spans `below` from edge to edge, within the edge tolerances.
fn pt_spans_pane(extent: Option<SampleRect>, below: SampleRect) -> bool {
    extent.is_some_and(|e| {
        e.x0 <= below.x0 + PT_LEFT_EDGE_TOLERANCE_PX
            && e.x1 + PT_RIGHT_EDGE_TOLERANCE_PX >= below.x1
    })
}

/// **A preview of a hostile document runs none of the document's script, applies none of its
/// stylesheet files, stays on its document after a scripted navigation and a meta refresh, and
/// still runs the app's own scroll report.**
///
/// ## The scenario
///
/// One launch. [`PT_BODY`] previews [`PT_FILE`] in place with `:WolfPreview`, waits past both
/// of its navigations, and takes capture A. It then wheels [`PT_WHEEL_DETENTS`] detents of
/// [`SCROLL_AXIS_VALUE`] at the pane's centre, reads Neovim's buffer name back, ends the app
/// with the prelude's `quit_app` and freezes the state. The cwd also holds [`PT_AWAY_FILE`] and
/// [`PT_STYLE_FILE`], so each refused load had something real to load.
///
/// Each extent is [`colour_extent`] over the pane below its strip, with the pane at
/// `OVERLAY_ORIGIN_*` as [`preview_theme_pane_area`] gives it.
///
/// ## Assertions
///
/// Preconditions panic first. The four assertions are each evaluated and collected, and the
/// test fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran, the capture and the frozen state exist, the probe is on screen | precondition |
/// | — | the frozen state holds a lone preview pane of [`PT_FILE`] | precondition |
/// | PT1 | A holds no [`PT_SCRIPT_COLOUR`] extent | discriminator |
/// | PT2 | A holds no [`PT_STYLE_COLOUR`] extent | discriminator |
/// | PT3 | A holds no [`PT_AWAY_COLOUR`] extent, and its [`PREVIEW_DARK_BG`] extent spans the pane | discriminator |
/// | PT4 | the frozen state's preview scroll lies in [`PT_SCROLL_RANGE`] | discriminator |
///
/// ## Premises, measured on WebKitGTK and by this smoke's own runs
///
/// - The content security policy and script markup off each stop an inline script and a
///   handler attribute by themselves, so PT1 reddens only with both layers removed.
/// - A body `<meta http-equiv=refresh>` asks the policy handler as `Other` with the target's
///   URI, so only that handler keeps the pane on its document; a script's `location.href`
///   change asks it too when script runs at all.
/// - The app's user scripts run in a document whatever its policy and markup setting, so
///   PT4's scroll report is the app's script, not the document's.
#[test]
fn hostile_preview_runs_no_script_and_keeps_its_document_under_cage() {
    const SMOKE: &str = "hostile_preview_runs_no_script_and_keeps_its_document_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let body = pt_body();
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (PT_FILE, body.as_str()),
            (PT_AWAY_FILE, PT_AWAY_BODY),
            (PT_STYLE_FILE, PT_STYLE_BODY),
        ],
    );

    let png_a = runtime_dir.join("wolf_gnome_pt_a.png");
    let read = runtime_dir.join("wolf_gnome_pt_read.txt");
    for path in [&png_a, &read] {
        clear_evidence(path, SMOKE);
    }
    let state = frozen_state_dir(&runtime_dir, "wolf_gnome_pt_state", SMOKE);

    let area = preview_theme_pane_area();
    let (area_x, area_y, area_w, area_h) = area;
    let probe_x = pixel_target(area_x + area_w / 2.0, "the probe's x");
    let probe_y = pixel_target(area_y + area_h / 2.0, "the probe's y");
    let script = format!("{EXTRAS_HELPERS}\n{PT_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &png_a);
    cmd.env("PT_SOURCE", PT_FILE)
        .env("PT_DETENTS", PT_WHEEL_DETENTS.to_string())
        .env("PT_AXIS_VALUE", SCROLL_AXIS_VALUE)
        .env("PT_PROBE_X", probe_x.to_string())
        .env("PT_PROBE_Y", probe_y.to_string())
        .env("PT_READ", &read)
        .env("PT_STATE", &state)
        .env("STATE_SRC", smoke_state_dir(&cwd));
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview trust scenario");
    if !status.code().is_some_and(|code| PT_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &png_a);
    }

    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&png_a, &read, &state],
        codes: PT_CODES,
    };

    // --- Preconditions ----------------------------------------------------------------
    evidence.require(&[&png_a, &read, &state], "A to the quit");
    let extents = read_output_extents(&cwd, SMOKE);
    assert_inside_extents(SMOKE, "the page probe", (probe_x, probe_y), extents);
    let scroll = saved_preview_scroll(SMOKE, &state, "the state frozen after the quit", PT_FILE);

    let below = pt_below_strip(area);
    let capture = decode_capture(&png_a, SMOKE, "capture A");
    let extent = |colour: Rgb8| colour_extent(&capture, below, colour, PT_EXTENT_MIN_RUN_PX);

    // --- The four assertions, collected ------------------------------------------------
    let mut failures = Vec::new();
    let script_paint = extent(PT_SCRIPT_COLOUR);
    pt_check(&mut failures, "PT1", script_paint.is_none(), || {
        format!(
            "A holds a #ff00ff extent {}: the document's inline script or its `onerror` \
             attribute ran in the preview. Both the content security policy and script markup \
             off must be gone for that, since each stops them alone.",
            pt_extent_text(script_paint)
        )
    });
    let style_paint = extent(PT_STYLE_COLOUR);
    pt_check(&mut failures, "PT2", style_paint.is_none(), || {
        format!(
            "A holds a #00ffff extent {}: the document's linked stylesheet {PT_STYLE_FILE} \
             applied, so the head carries no content security policy refusing it.",
            pt_extent_text(style_paint)
        )
    });
    let away = extent(PT_AWAY_COLOUR);
    let dark = extent(PREVIEW_DARK_BG);
    pt_check(
        &mut failures,
        "PT3",
        away.is_none() && pt_spans_pane(dark, below),
        || {
            format!(
                "A holds a #00ff00 extent {} and a PREVIEW_DARK_BG extent {}, against the pane \
                 {}..{}. A green extent means the pane navigated to {PT_AWAY_FILE}: the policy \
                 handler let through a navigation the pane did not issue, the meta refresh or \
                 the scripted one. No green and no spanning dark extent means the pane shows \
                 neither its document nor the away page: blank, or painted over.",
                pt_extent_text(away),
                pt_extent_text(dark),
                below.x0,
                below.x1
            )
        },
    );
    pt_check(
        &mut failures,
        "PT4",
        scroll.is_some_and(|s| PT_SCROLL_RANGE.contains(&s)),
        || {
            format!(
                "the quit saved the preview's scroll as {scroll:?}, not a fraction in \
                 {PT_SCROLL_RANGE:?}, after {PT_WHEEL_DETENTS} detents at ({probe_x}, \
                 {probe_y}). 0 or None means the app's own scroll report did not run on the \
                 hostile page, as when JavaScript is off altogether rather than only the \
                 document's markup, or the pane had left its document."
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the four assertions failed. Capture kept at {}; state at {}.\n{}",
        failures.len(),
        png_a.display(),
        state.display(),
        failures.join("\n")
    );
}

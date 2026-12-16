//! Smokes of the preview's trust rules (specs/preview-trust.md):
//!
//! - [`hostile_preview_runs_no_script_and_keeps_its_document_under_cage`]: in a preview of a
//!   hostile document none of the document's script runs, its stylesheet file is refused, its
//!   scripted navigation and its meta refresh leave the pane on its document, and the app's own
//!   scroll report still runs on it.
//! - [`refused_preview_link_says_why_in_the_toast_under_cage`]: a real click on a link of a
//!   scheme the policy refuses is refused, and the message toast says why.
//! - [`preview_images_load_through_the_scheme_under_cage`]: a relative image loads through the
//!   `wolf-preview` scheme, while a `file:` image and a symlink out of the project do not.
//!
//! The observables are raw pixels, the frozen window state, the cage log and Neovim's
//! `:messages`. Nothing is OCRed, so no fixture name can satisfy an assertion, and no fixture
//! has a `RELAUNCH_FIXTURE_NAMES` row.

use super::extras::{saved_preview_scroll, Evidence, EXTRAS_HELPERS};
use super::pointer::SCROLL_AXIS_VALUE;
use super::preview::{colour_extent, preview_theme_pane_area, PREVIEW_DARK_BG, PREVIEW_DARK_FG};
use super::*;
use wolf_core::preview::link::SCHEME_REFUSAL;
use wolf_gnome::preview_link::refusal_message;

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
/// A box rather than the whole page, so the document's text still shows below it and PT3
/// judges the navigation alone.
const PT_PAINT_JS: &str = "var d = document.createElement('div'); d.style.height = '96px'; \
     d.style.background = '#ff00ff'; document.body.prepend(d);";

/// How many one-line paragraphs follow the hostile blocks: a page several viewports tall, so
/// [`PT_WHEEL_DETENTS`] scroll it well inside [`PT_SCROLL_RANGE`].
///
/// Consecutive paragraphs follow each other at the 24 px line height with no gap
/// (specs/markdown-stylesheet.md#paragraphs), so the page is one line box per paragraph, and
/// it takes this many to keep it that tall.
const PT_PARAGRAPHS: usize = 160;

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

/// The fewest pixels of the page's body text, `Normal`'s [`PREVIEW_DARK_FG`], the pane below its
/// strip must carry for PT3: the document's paragraphs, drawn.
///
/// An acceptance criterion, set well under the base code's reading. The away page draws no
/// text, and neither does a blank pane, whose background is the editor's own `Normal` and so
/// tells it from the document no better than the document's background does.
const PT_MIN_TEXT_INK_PX: usize = 200;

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
pub(crate) fn pt_check(
    failures: &mut Vec<String>,
    id: &str,
    holds: bool,
    failure: impl FnOnce() -> String,
) {
    if !holds {
        failures.push(format!("{id}: {}", failure()));
    }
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
/// | PT3 | A holds no [`PT_AWAY_COLOUR`] extent, and at least [`PT_MIN_TEXT_INK_PX`] pixels of [`PREVIEW_DARK_FG`] | discriminator |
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
    let text = capture.count_exactly(below, PREVIEW_DARK_FG);
    eprintln!(
        "{SMOKE} readings: #00ff00 extent {}; PREVIEW_DARK_FG pixels below the strip {text}",
        pt_extent_text(away)
    );
    pt_check(
        &mut failures,
        "PT3",
        away.is_none() && text >= PT_MIN_TEXT_INK_PX,
        || {
            format!(
                "A holds a #00ff00 extent {} and {text} pixels of the document's body text \
                 PREVIEW_DARK_FG = {PREVIEW_DARK_FG:?} in {below:?} (needs no extent and at least \
                 {PT_MIN_TEXT_INK_PX}). A green extent means the pane navigated to \
                 {PT_AWAY_FILE}: the policy handler let through a navigation the pane did not \
                 issue, the meta refresh or the scripted one. No green and too little text means \
                 the pane shows neither its document nor the away page: blank, or painted over.",
                pt_extent_text(away)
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

/// The Markdown source the refused-link smoke previews in place. Its name carries no asserted
/// term.
const LR_FILE: &str = "lrsrc.md";

/// The body of [`LR_FILE`]: one paragraph holding a link of a scheme outside `LAUNCH_SCHEMES`,
/// drawn as a block twice the viewport's height, so the pane's centre is on it whatever the
/// page's margins. The policy's `style-src 'unsafe-inline'` admits the inline style.
const LR_BODY_MD: &str =
    "<a href=\"ssh://example.invalid/lr\" style=\"display:block;height:200vh\">Refused link</a>";

/// What each of [`LR_BODY`]'s exit codes means, for failure messages.
const LR_CODES: &str = "Exit 158: Neovim did not answer the `:messages` readback after the \
     click, so keys went to the web view or Neovim is stuck.";

/// Body of [`refused_preview_link_says_why_in_the_toast_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// Preview [`LR_FILE`] in place, park the pointer, then click the pane's centre, capture the
/// screen for post-mortem and write Neovim's `:messages` to `$LR_READ`, after a first line of
/// its own so an empty history still writes the file.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `158` | Neovim did not answer the readback |
const LR_BODY: &str = r#"
PREVIEW_SETTLE=3.0

nvim_ex "e $LR_SOURCE"
nvim_ex "WolfPreview"
sleep "$PREVIEW_SETTLE"
hsend motion 1 1
sleep "$SETTLE"

# The motion from (1, 1) crosses into the pane, so the press lands on a pointer WebKit tracked.
hsend motion "$LR_CLICK_X" "$LR_CLICK_Y"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"
sleep "$SETTLE"
grim "$OUT_PNG"

wtype -- ":call writefile(['lr readback'] + split(execute('messages'), \"\\n\"), '$LR_READ')"
wtype -k Return
wait_file "$LR_READ" || exit 158

hsend quit
exit 0
"#;

/// **A real click on a preview link whose scheme the policy refuses is refused, and the message
/// toast says why.**
///
/// ## The scenario
///
/// One launch. [`LR_BODY`] previews [`LR_FILE`] in place with `:WolfPreview`, parks the pointer,
/// clicks the centre of [`preview_theme_pane_area`], which the fixture's link covers, and writes
/// Neovim's `:messages` back. The toast is Neovim's `ext_messages`, and an `ErrorMsg`
/// `nvim_echo` with history on is kept in `:messages`, which is what LR2 reads.
///
/// No smoke clicks an `http`, `https` or `mailto` link: under `cage` the launcher invokes
/// nothing, and on a developer's host it would open their browser.
///
/// ## Assertions
///
/// Preconditions panic first. The two assertions are each evaluated and collected, and the test
/// fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran, the readback exists, the click is on screen | precondition |
/// | LR1 | the cage log holds [`SCHEME_REFUSAL`] | discriminator |
/// | LR2 | the `:messages` readback holds [`refusal_message`] of [`SCHEME_REFUSAL`] | discriminator |
///
/// LR1 is also the smoke's measure of its own premise, that the click lands on the link: the
/// pane prints the refusal only for a navigation WebKit raised from it. Under `cage` the launcher
/// fails an `ssh:` link, and `launch_uri` prints only its "launch failed" line, which does not
/// hold [`SCHEME_REFUSAL`]; so a link handed to the launcher leaves LR1 red, not a handler run.
#[test]
fn refused_preview_link_says_why_in_the_toast_under_cage() {
    const SMOKE: &str = "refused_preview_link_says_why_in_the_toast_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(LR_FILE, LR_BODY_MD)]);

    let png = runtime_dir.join("wolf_gnome_lr.png");
    let read = runtime_dir.join("wolf_gnome_lr_read.txt");
    for path in [&png, &read] {
        clear_evidence(path, SMOKE);
    }

    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    let click_x = pixel_target(area_x + area_w / 2.0, "the click's x");
    let click_y = pixel_target(area_y + area_h / 2.0, "the click's y");
    let script = format!("{EXTRAS_HELPERS}\n{LR_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &png);
    cmd.env("LR_SOURCE", LR_FILE)
        .env("LR_CLICK_X", click_x.to_string())
        .env("LR_CLICK_Y", click_y.to_string())
        .env("LR_READ", &read);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless refused-link scenario");
    if !status.code().is_some_and(|code| LR_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &png);
    }

    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&read],
        codes: LR_CODES,
    };

    // --- Preconditions ----------------------------------------------------------------
    evidence.require(&[&read], "the readback");
    let extents = read_output_extents(&cwd, SMOKE);
    assert_inside_extents(SMOKE, "the click", (click_x, click_y), extents);
    let messages = std::fs::read_to_string(&read).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: could not read the `:messages` readback {}: {e}",
            read.display()
        )
    });
    let log_path = runtime_dir.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&log_path).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: could not read the cage log {}: {e}. `cage_command` sends the app's stderr \
             there, so this smoke cannot see what the pane printed.",
            log_path.display()
        )
    });

    // --- The two assertions, collected -------------------------------------------------
    let mut failures = Vec::new();
    pt_check(&mut failures, "LR1", log.contains(SCHEME_REFUSAL), || {
        format!(
            "the cage log {} does not hold the scheme refusal {SCHEME_REFUSAL:?}. Either the \
             click at ({click_x}, {click_y}) missed the link, so WebKit raised no navigation, or \
             the `ssh:` link was handed to the launcher, which fails it under `cage`, so \
             `launch_uri` printed a \"launch failed\" line instead of the refusal. Capture kept \
             at {}.",
            log_path.display(),
            png.display()
        )
    });
    let expected = refusal_message(SCHEME_REFUSAL);
    pt_check(&mut failures, "LR2", messages.contains(&expected), || {
        format!(
            "the `:messages` readback does not hold {expected:?}; it reads {messages:?}. With \
             LR1 green, the pane refused the link but never echoed why through core's \
             `echo_error`; with LR1 red too, nothing was refused."
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the two assertions failed. Readback at {}.\n{}",
        failures.len(),
        read.display(),
        failures.join("\n")
    );
}

/// The Markdown source the image smoke previews in place. Its name carries no asserted term.
const IM_FILE: &str = "imsrc.md";

/// The image beside [`IM_FILE`] that the page names relatively, so it loads through the
/// `wolf-preview` scheme.
const IM_RED_FILE: &str = "red.png";

/// The image in the project that the page names by an absolute `file:` URI.
const IM_BLUE_FILE: &str = "blue.png";

/// The symlink in the project that the page names relatively, to [`IM_GREEN_FILE`] outside it.
const IM_LINK_FILE: &str = "link.png";

/// The image outside the project, in the directory that holds the project.
const IM_GREEN_FILE: &str = "green.png";

/// The colour of [`IM_RED_FILE`]'s one pixel.
const IM_RED: Rgb8 = (0xff, 0x00, 0x00);

/// The colour of [`IM_BLUE_FILE`]'s one pixel.
const IM_BLUE: Rgb8 = (0x00, 0x00, 0xff);

/// The colour of [`IM_GREEN_FILE`]'s one pixel.
const IM_GREEN: Rgb8 = (0x00, 0xff, 0x00);

/// The side, in CSS pixels, each image is drawn at.
const IM_SIDE_PX: usize = 96;

/// How many pixels of a colour a row or a column must carry for [`colour_extent`] to count it:
/// half an image's side, so a drawn image counts and a stray pixel of a pure colour does not.
const IM_EXTENT_MIN_RUN_PX: usize = IM_SIDE_PX / 2;

/// The body of [`IM_FILE`]: the three images, one paragraph each, at [`IM_SIDE_PX`] square.
fn im_body(blue: &Path) -> String {
    let side = IM_SIDE_PX;
    format!(
        "<img src=\"{IM_RED_FILE}\" width=\"{side}\" height=\"{side}\">\n\n\
         <img src=\"file://{}\" width=\"{side}\" height=\"{side}\">\n\n\
         <img src=\"{IM_LINK_FILE}\" width=\"{side}\" height=\"{side}\">",
        blue.display()
    )
}

/// Writes a one-pixel PNG of `colour` at `path`.
fn im_write_pixel(path: &Path, colour: Rgb8, smoke: &str) {
    let surface = ImageSurface::create(Format::Rgb24, 1, 1)
        .unwrap_or_else(|e| panic!("{smoke}: could not make a 1x1 surface: {e}"));
    {
        let cr = Context::new(&surface)
            .unwrap_or_else(|e| panic!("{smoke}: could not draw on the 1x1 surface: {e}"));
        let (r, g, b) = colour;
        cr.set_source_rgb(
            f64::from(r) / 255.0,
            f64::from(g) / 255.0,
            f64::from(b) / 255.0,
        );
        cr.paint()
            .unwrap_or_else(|e| panic!("{smoke}: could not paint the 1x1 surface: {e}"));
    }
    let mut file = std::fs::File::create(path)
        .unwrap_or_else(|e| panic!("{smoke}: could not create {}: {e}", path.display()));
    surface
        .write_to_png(&mut file)
        .unwrap_or_else(|e| panic!("{smoke}: could not write {}: {e}", path.display()));
}

/// Body of [`preview_images_load_through_the_scheme_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`]: preview [`IM_FILE`] in place, park the pointer
/// and capture the screen. It adds no exit code to [`POINTER_PREAMBLE`]'s.
const IM_BODY: &str = r#"
PREVIEW_SETTLE=3.0

nvim_ex "e $IM_SOURCE"
nvim_ex "WolfPreview"
sleep "$PREVIEW_SETTLE"
hsend motion 1 1
sleep "$SETTLE"
grim "$OUT_PNG"

hsend quit
exit 0
"#;

/// **A preview's relative image loads through the `wolf-preview` scheme, while an image named by
/// a `file:` URI and an image reached through a symlink out of the project do not.**
///
/// ## The scenario
///
/// One launch. The project holds [`IM_FILE`], [`IM_RED_FILE`], [`IM_BLUE_FILE`] and
/// [`IM_LINK_FILE`], a symlink to [`IM_GREEN_FILE`] in the directory that holds the project.
/// Each image is one pixel of its colour, which the page draws [`IM_SIDE_PX`] square.
/// [`IM_BODY`] previews [`IM_FILE`] in place with `:WolfPreview` and takes one capture. Each
/// extent is [`colour_extent`] over the pane below its strip.
///
/// ## Assertions
///
/// Preconditions panic first. The three assertions are each evaluated and collected, and the
/// test fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran and the capture exists | precondition |
/// | S1a | the capture holds an [`IM_RED`] extent | discriminator |
/// | S1b | the capture holds no [`IM_BLUE`] extent | discriminator |
/// | S1c | the capture holds no [`IM_GREEN`] extent | discriminator |
///
/// S1a is also the measure of the other two's premise, that the page rendered and drew its
/// images: an absent blue or green means something only beside a red that is present.
///
/// ## Premises
///
/// - Measured with the page at a `file:` base, where all three images load: each draws as an
///   [`IM_SIDE_PX`]-pixel square of its exact colour, which [`colour_extent`] finds.
/// - Measured with the page at the `wolf-preview` base: WebKitGTK loads no `file:` subresource.
///   S1b holds under the scheme and reddens with the base back at `file:`.
#[test]
fn preview_images_load_through_the_scheme_under_cage() {
    const SMOKE: &str = "preview_images_load_through_the_scheme_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let outside = cwd
        .parent()
        .unwrap_or_else(|| panic!("{SMOKE}: the cwd {} has no parent", cwd.display()))
        .to_path_buf();
    let blue = cwd.join(IM_BLUE_FILE);
    let body = im_body(&blue);
    write_relaunch_fixtures(SMOKE, &cwd, &[(IM_FILE, body.as_str())]);
    im_write_pixel(&cwd.join(IM_RED_FILE), IM_RED, SMOKE);
    im_write_pixel(&blue, IM_BLUE, SMOKE);
    im_write_pixel(&outside.join(IM_GREEN_FILE), IM_GREEN, SMOKE);
    std::os::unix::fs::symlink(outside.join(IM_GREEN_FILE), cwd.join(IM_LINK_FILE))
        .unwrap_or_else(|e| panic!("{SMOKE}: could not link {IM_LINK_FILE}: {e}"));

    let png = runtime_dir.join("wolf_gnome_im.png");
    clear_evidence(&png, SMOKE);

    let script = format!("{EXTRAS_HELPERS}\n{IM_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &png);
    cmd.env("IM_SOURCE", IM_FILE);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview image scenario");
    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &png);

    let below = pt_below_strip(preview_theme_pane_area());
    let capture = decode_capture(&png, SMOKE, "the capture");
    let extent = |colour: Rgb8| colour_extent(&capture, below, colour, IM_EXTENT_MIN_RUN_PX);

    let mut failures = Vec::new();
    let red = extent(IM_RED);
    pt_check(&mut failures, "S1a", red.is_some(), || {
        format!(
            "the capture holds no #ff0000 extent: {IM_RED_FILE}, beside the source in the \
             project, did not load through the preview scheme, or the page did not render. The \
             pane's background extent is {}.",
            pt_extent_text(extent(PREVIEW_DARK_BG))
        )
    });
    let blue_drawn = extent(IM_BLUE);
    pt_check(&mut failures, "S1b", blue_drawn.is_none(), || {
        format!(
            "the capture holds a #0000ff extent {}: {IM_BLUE_FILE}, named by a `file:` URI, \
             loaded, so the page still reaches the file origin.",
            pt_extent_text(blue_drawn)
        )
    });
    let green = extent(IM_GREEN);
    pt_check(&mut failures, "S1c", green.is_none(), || {
        format!(
            "the capture holds a #00ff00 extent {}: {IM_LINK_FILE}, a symlink in the project to \
             {IM_GREEN_FILE} outside it, was served.",
            pt_extent_text(green)
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the three assertions failed. Capture kept at {}.\n{}",
        failures.len(),
        png.display(),
        failures.join("\n")
    );
}

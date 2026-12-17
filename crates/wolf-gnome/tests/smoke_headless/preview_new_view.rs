//! A preview view created after launch renders its document on a session bus that can
//! activate no desktop portal.

use super::config::APPEARANCE_FORCED_DARK;
use super::preview::{EDIT_QUERY, PREVIEW_QUERY, PREVIEW_READBACK_PREFIX};
use super::preview_appearance::{preview_theme_band_rows, preview_theme_pane_area};
use super::preview_picker::{
    seed_pickover_heading, PICKOVER_CONTROL_MIN_INK_PX, PICKOVER_OTHER_FILE,
    PICKOVER_OTHER_HEADING, PICKOVER_SOURCE_FILE, PICKOVER_SOURCE_HEADING,
    PICKOVER_SOURCE_PARAGRAPH,
};
use super::*;

/// The prefix of the stderr line the app prints when its `gtk-xft-dpi` pin in
/// `crates/wolf-gnome/src/app.rs` fires, i.e. when GTK came up with the dpi unset.
///
/// Re-typed rather than imported, for this binary's usual reason: an assertion that read
/// the app's own constant would hold for whatever the line became. The new-view smoke,
/// which discriminates the pin, asserts its cage log carries it, which is what
/// makes its green mean "the pin ran" rather than "something else supplied a dpi".
/// [`SMOKE_GTK_SETTINGS_INI`] carries no dpi, but GTK also reads the `gtk-4.0/settings.ini`
/// under its compiled-in sysconfdir, which `XDG_CONFIG_DIRS` does not replace, and a
/// build or host that sets one there leaves the pin idle and the smoke green.
const DPI_PIN_STDERR_PREFIX: &str = "wolf-xft-dpi-pinned:";

/// New-view smoke: the window-list readback taken BEFORE the split, with the preview
/// live in the right of two panes.
///
/// Under `XDG_RUNTIME_DIR` for `PICKOVER_WINS_NAME`'s reason. The smoke OCRs nothing, so
/// the name has no `RELAUNCH_FIXTURE_NAMES` row.
pub(crate) const NEWVIEW_WINS_BEFORE_NAME: &str = "wolf_gnome_newview_wins_a.txt";

/// The same readback taken AFTER the split. See [`NEWVIEW_WINS_BEFORE_NAME`].
pub(crate) const NEWVIEW_WINS_AFTER_NAME: &str = "wolf_gnome_newview_wins_b.txt";

/// The same readback taken once the other file's pane is closed, with the preview the
/// only pane. See [`NEWVIEW_WINS_BEFORE_NAME`].
pub(crate) const NEWVIEW_WINS_ALONE_NAME: &str = "wolf_gnome_newview_wins_alone.txt";

/// Where the scenario writes `dbus-send`'s reply to `ListActivatableNames`, before the
/// app launches. Under `XDG_RUNTIME_DIR`; written by the shell, so nothing draws it.
const NEWVIEW_ACTIVATABLE_NAME: &str = "wolf_gnome_newview_activatable.txt";

/// The CONTROL capture: the preview live in the view it opened with, before the split.
/// Retained after the run, as `PICKOVER_CONTROL_PNG_NAME` is.
const NEWVIEW_CONTROL_PNG_NAME: &str = "wolf_gnome_newview_control.png";

/// The SAMPLE capture: the same preview after the split.
const NEWVIEW_SAMPLE_PNG_NAME: &str = "wolf_gnome_newview_sample.png";

/// Name suffix of this smoke's config directory sibling.
const NEWVIEW_SUFFIX: &str = "-newview";

/// The bus daemon's own name, which `ListActivatableNames` may report on a bus with no
/// service directory. Re-typed, as every bus name in this binary is.
const BUS_DAEMON_NAME: &str = "org.freedesktop.DBus";

/// The desktop portal's well-known name: the one service whose activation supplies the
/// `gtk-xft-dpi` the app's own pin exists for, and so the one this smoke's bus must not
/// offer.
const PORTAL_BUS_NAME: &str = "org.freedesktop.portal.Desktop";

/// The NEW-VIEW scenario, run as a single `sh -c` string inside ONE `cage`:
/// `PICKOVER_SCENARIO`'s split-and-preview opening, a CONTROL capture, the other file's
/// pane closed so the preview is the only pane, then Edit in Another Pane from the
/// preview, which splits the preview's own pane, and a SAMPLE capture.
///
/// ## Why the split is of the preview's pane
///
/// The defect needs a preview web view created after launch on a host GTK has not yet
/// allocated. The view the in-place Preview opens is created in a pane already on
/// screen and renders whatever the dpi; measured, the preview after a split of its own
/// pane is shown by a view created with the new layout, first rendered while its host
/// is 0×0.
///
/// ## Why the other file's pane is closed first
///
/// Edit in Another Pane reuses a pane already beside the preview, which binds the
/// source there and creates no view. From a lone pane `WolfCore::other_pane_window` answers
/// `Some(0)`, a split, so core splits the preview's own pane: the new right window keeps the
/// preview and the original one takes the source.
///
/// ## The bus probe comes first
///
/// Before the app launches, `dbus-send` asks this cage's bus what it can activate and
/// writes the reply under the runtime directory. The defect only shows where no portal
/// can be activated, so the smoke states that premise from the bus itself rather than
/// from the configuration file alone.
///
/// ## Exit codes
///
/// * `11` — the app died before it was ready for input (the shared convention).
/// * `14` — the readback before the split never appeared.
/// * `15` — the readback after the split never appeared: the first leg's keys
///   reached Neovim, so the palette leg is what lost them.
/// * `16` — the readback with the preview alone never appeared: the `<C-w>h` and
///   `<C-w>c` chords lost the keyboard, or the app died closing the pane.
/// * `17` — `dbus-send` failed or is missing, so nothing below can say which bus the
///   app ran on.
const NEWVIEW_SCENARIO: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
WAIT_INTERVAL=0.2
SETTLE=1.0
FILE_TRIES=100
# PREVIEW_SETTLE -- budgeted FROM THE CALL; PREVIEW_SCENARIO's doc comment carries the
# measurement. Spent after the cold open and again after the split.
PREVIEW_SETTLE=2.0

# --- Step 0: what this cage's private bus can activate -----------------------
dbus-send --session --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus.ListActivatableNames >"$ACTIVATABLE" || exit 17

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome new-view smoke"

wait_file() {
    f=$1
    t=0
    while [ "$t" -lt "$FILE_TRIES" ]; do
        if [ -s "$f" ]; then
            return 0
        fi
        t=$((t + 1))
        sleep "$WAIT_INTERVAL"
    done
    echo "wolf-gnome new-view smoke: readback file $f never appeared (or stayed empty)." >&2
    return 1
}

# --- Step 1: the OTHER file in the starting pane -----------------------------
wtype -- ":e $OTHER_FILE"
wtype -k Return
sleep "$SETTLE"

# --- Step 2: split, and open the SOURCE in the new (right) pane --------------
wtype -M ctrl -k w -m ctrl
wtype -k v
sleep "$SETTLE"

wtype -- ":e $SRC_FILE"
wtype -k Return
sleep "$SETTLE"

# --- Step 3: the IN-PLACE Preview, into the right pane -----------------------
wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$PREVIEW_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$PREVIEW_SETTLE"

# --- Step 4: NEOVIM's own answer before the split ----------------------------
wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$WINS_BEFORE')"
wtype -k Return
wait_file "$WINS_BEFORE" || exit 14

# Let the cmdline strip clear before the control capture.
sleep "$SETTLE"

# --- Step 5: the CONTROL capture ---------------------------------------------
grim "$OUT_PNG_CONTROL"

# --- Step 5a: close the other file's pane, leaving the preview alone ----------
# With a pane beside it, Edit in Another Pane reuses that pane and creates no view.
wtype -M ctrl -k w -m ctrl
wtype -k h
sleep "$SETTLE"
wtype -M ctrl -k w -m ctrl
wtype -k c
sleep "$SETTLE"
wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$WINS_ALONE')"
wtype -k Return
wait_file "$WINS_ALONE" || exit 16
sleep "$SETTLE"

# --- Step 6: EDIT IN ANOTHER PANE, from the preview --------------------------
# The preview is the active and only pane, so this splits the preview's own pane: the new
# right half keeps the preview, shown by a view created then, and the original takes the source.
wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$EDIT_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$PREVIEW_SETTLE"

# --- Step 7: NEOVIM's own answer after the split -----------------------------
wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$WINS_AFTER')"
wtype -k Return
wait_file "$WINS_AFTER" || exit 15
sleep "$SETTLE"

# --- Step 8: the SAMPLE capture ----------------------------------------------
grim "$OUT_PNG_SAMPLE"

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

/// A Markdown preview whose web view is created after launch, on a host GTK has not yet
/// allocated, renders its document — on a session bus that can activate no desktop
/// portal.
///
/// ## What it proves that nothing else does
///
/// Measured: with no portal reachable, GTK leaves `gtk-xft-dpi` unset, and a WebView
/// created after launch whose host is still 0×0 when it first renders lays its page
/// out at a 0×0 viewport and stays there — realized, mapped and sized, its DOM present,
/// and blank. The preview after a split of its own pane is such a view. The app pins
/// `gtk-xft-dpi` itself when it is unset, in `crates/wolf-gnome/src/app.rs`, and this
/// smoke is that pin's end-to-end evidence. A NixOS host masked the defect, because a
/// cage's bus could activate the host's portal through its service directories, while
/// every container and every minimal desktop showed it; [`smoke_bus_config`] makes
/// every host the second kind, and [`SMOKE_GTK_SETTINGS_INI`] deliberately sets no dpi.
///
/// The claim is made on pixels, with a control taken in the same launch, and with the
/// bus premise asserted rather than assumed.
///
/// ## The pair, and the halves
///
/// The control capture is taken with the preview live in the view it opened with; the sample after
/// Edit in Another Pane has split the preview's pane, which keeps the preview in the right window.
/// In each, the pane area below the strips and above the cmdline strip is cut at its midpoint, and
/// each half's pixels of the `h1`'s pure white, which [`seed_pickover_heading`] seeds and returns,
/// are counted. The right half must clear [`PICKOVER_CONTROL_MIN_INK_PX`], a floor reused from the
/// picker smoke rather than re-measured.
///
/// The editor draws a level-1 heading in that white too, since Neovim's treesitter highlighter
/// draws it in the seeded group. The control's left pane shows [`PICKOVER_OTHER_HEADING`], at level
/// 2, and must hold no ink; the sample's left half shows the source's own `h1` in that white, and
/// no assertion reads it.
///
/// **Ink is the sole discriminator.** The page's background is the editor's own `Normal`, and
/// so is the view's background before the page paints, so no colour but the document's ink
/// tells a rendered preview from a blank one. The 0×0-viewport view draws no document and reads
/// no white pixels; zero ink is the defect, or an empty document, which the control rules out
/// for the same source.
///
/// A green sample does not prove the pin by itself: a dpi from anywhere else renders
/// the view just as well. Assertion 9 is what ties the green to the pin — the cage log
/// must carry its [`DPI_PIN_STDERR_PREFIX`] line. It comes LAST, so removing the pin
/// still reaches assertion 8 and reads the discriminator's own red.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition — the scenario ran to completion |
/// | 2 | the bus's `ListActivatableNames` reply was read, and names nothing but the bus daemon itself — no [`PORTAL_BUS_NAME`] | precondition — the configuration this smoke's red needs: a portal reachable supplies the dpi and masks the defect |
/// | 3 | both PNGs present, each decoding at the pinned output size | precondition |
/// | 4 | readback before is the preview scratch plus the other file | precondition — a preview exists in one of exactly two panes before the split |
/// | 5 | readback alone is the preview scratch only | precondition — the other file's pane is closed, so the preview is a lone pane and the Edit leg must split it |
/// | 6 | readback after is the preview scratch and the source | precondition — Edit in Another Pane split the preview's pane and kept the preview |
/// | 7 | in the CONTROL, the right half clears the ink floor and the left half holds no ink | **paired control** — the view the preview opened with rendered the document in the right pane, so a red sample is about the view created by the split and not the cold open |
/// | 8 | in the SAMPLE, the right half clears the ink floor | **discriminator** — the view created by the split renders its document |
/// | 9 | the cage log carries [`DPI_PIN_STDERR_PREFIX`] | **non-vacuity** — the pin ran, so a green assertion 8 is the pin's evidence and not a dpi from elsewhere |
///
/// Without that pin, row 8 is red on every host, which is a finding rather than a flake.
/// On a bus that can activate a portal, or with a dpi reaching GTK any other way, row 8
/// holds without the pin; row 2, the guard's check 15 and row 9 are what refuse those.
///
/// ## The conventions it obeys
///
/// A fresh temp working directory; [`require_smoke_env`]'s cage slot and runtime
/// directory for the whole body; one `sh -c` string through [`cage_command`]; a config
/// directory of its own pinning the dark appearance the heading's colour is measured at; and
/// distinct exit codes for each readback and for the bus probe. It asserts no OCR term,
/// so it contributes no `ASSERTED_OCR_TERMS` row and its names no
/// `RELAUNCH_FIXTURE_NAMES` row; it reuses the picker smoke's two fixtures.
#[test]
fn preview_created_after_launch_renders_without_a_portal_under_cage() {
    const SMOKE: &str = "preview_created_after_launch_renders_without_a_portal_under_cage";
    const CONTROL_LABEL: &str = "the control capture (preview live, before the split)";
    const SAMPLE_LABEL: &str = "the sample capture (after the preview's pane split)";
    // How `dbus-send --print-reply` prints an array and one string element of it.
    const REPLY_ARRAY_OPEN: &str = "array [";
    const REPLY_STRING_HEAD: &str = "string \"";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    // A fresh temp cwd, mandatory: the captive Neovim's swap directory is keyed on it.
    let cwd = make_temp_cwd();
    let source_body = format!("{PICKOVER_SOURCE_HEADING}\n\n{PICKOVER_SOURCE_PARAGRAPH}");
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (PICKOVER_SOURCE_FILE, source_body.as_str()),
            (PICKOVER_OTHER_FILE, PICKOVER_OTHER_HEADING),
        ],
    );
    let heading_ink = seed_pickover_heading(&smoke_state_dir(&cwd));

    // Forced dark, for the picker smoke's reason: the page's other colours are Neovim's dark ones.
    let config = smoke_config_dir_at(
        &cwd,
        NEWVIEW_SUFFIX,
        SMOKE_FONT_PT,
        APPEARANCE_FORCED_DARK,
        None,
    );

    let control_png = runtime_dir.join(NEWVIEW_CONTROL_PNG_NAME);
    let sample_png = runtime_dir.join(NEWVIEW_SAMPLE_PNG_NAME);
    let wins_before = runtime_dir.join(NEWVIEW_WINS_BEFORE_NAME);
    let wins_alone = runtime_dir.join(NEWVIEW_WINS_ALONE_NAME);
    let wins_after = runtime_dir.join(NEWVIEW_WINS_AFTER_NAME);
    let activatable = runtime_dir.join(NEWVIEW_ACTIVATABLE_NAME);
    for path in [
        &control_png,
        &sample_png,
        &wins_before,
        &wins_alone,
        &wins_after,
        &activatable,
    ] {
        clear_evidence(path, SMOKE);
    }

    let mut cmd = cage_command(NEWVIEW_SCENARIO, &cwd, &runtime_dir);
    cmd.env("WOLF_BIN", bin)
        // Chained AFTER `cage_command`, deliberately winning over the shared config directory.
        .env("WOLF_CONFIG_DIR", &config)
        .env("SRC_FILE", PICKOVER_SOURCE_FILE)
        .env("OTHER_FILE", PICKOVER_OTHER_FILE)
        .env("PREVIEW_QUERY", PREVIEW_QUERY)
        .env("EDIT_QUERY", EDIT_QUERY)
        .env("OUT_PNG_CONTROL", &control_png)
        .env("OUT_PNG_SAMPLE", &sample_png)
        .env("WINS_BEFORE", &wins_before)
        .env("WINS_ALONE", &wins_alone)
        .env("WINS_AFTER", &wins_after)
        .env("ACTIVATABLE", &activatable);

    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless new-view scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage new-view scenario exited unsuccessfully ({status}). Exit 17: \
         `dbus-send` failed or is not on PATH — it comes from the devShell's `pkgs.dbus`, beside \
         `dbus-run-session` — so nothing says which bus the app ran on. Exit 11: the app died \
         before it was ready for input, a LAUNCH failure. Exit 14: the readback BEFORE the \
         split never appeared at {}, so keys are not reaching Neovim at all. Exit 16: the \
         readback with the preview ALONE never appeared at {}, so closing the other file's \
         pane lost the keyboard or killed the app. Exit 15: the readback AFTER the split never \
         appeared at {}, although the earlier ones did, so the Edit in Another Pane leg lost \
         the keyboard. Any OTHER status is `grim` or `wtype` failing under `set -eu`. This \
         assertion says nothing about what the preview drew.",
        wins_before.display(),
        wins_alone.display(),
        wins_after.display()
    );

    // --- Assertion 2 (precondition): the bus can activate no portal -------------
    let reply = read_readback(&activatable, SMOKE);
    let names: Vec<&str> = reply
        .lines()
        .filter_map(|line| line.trim().strip_prefix(REPLY_STRING_HEAD))
        .map(|rest| rest.trim_end_matches('"'))
        .collect();
    let activatable_services: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| *name != BUS_DAEMON_NAME)
        .collect();
    let verdict = if !reply.contains(REPLY_ARRAY_OPEN) {
        "NOT a `dbus-send --print-reply` array reply at all, so nothing below could say which \
         services the bus offered"
    } else if activatable_services.contains(&PORTAL_BUS_NAME) {
        "a bus that can activate the desktop PORTAL: the configuration carries a service \
         directory that reaches one, the portal supplies the dpi, and assertion 8 would stay \
         green with the app's `gtk-xft-dpi` pin deleted"
    } else if !activatable_services.is_empty() {
        "a bus with service directories: no portal among them today, but the configuration is \
         not the service-less one `smoke_bus_config` writes"
    } else {
        "a bus that activates nothing, as required"
    };
    assert!(
        reply.contains(REPLY_ARRAY_OPEN) && activatable_services.is_empty(),
        "{SMOKE}: the cage's bus answered ListActivatableNames with {names:?}, which is {verdict}. \
         It must name nothing but {BUS_DAEMON_NAME:?}. Check \
         `every_cage_gets_a_private_runtime_dir_and_no_host_session`'s checks 11 and 12, which \
         read the same configuration statically. Raw reply at {}:\n{reply}",
        activatable.display()
    );

    // Assertion 3 (precondition): presence first, so "grim wrote nothing" is not a decode error.
    assert_png_present(SMOKE, &control_png);
    assert_png_present(SMOKE, &sample_png);
    let control = decode_capture(&control_png, SMOKE, CONTROL_LABEL);
    let sample = decode_capture(&sample_png, SMOKE, SAMPLE_LABEL);

    // --- Assertion 4 (precondition): a preview in one of two panes, before -----
    let preview_name = format!("{PREVIEW_READBACK_PREFIX}{PICKOVER_SOURCE_FILE}");
    let want_before = {
        let mut want = vec![preview_name.clone(), PICKOVER_OTHER_FILE.to_string()];
        want.sort();
        want
    };
    let got_before = read_window_buffer_names(&wins_before, SMOKE);
    assert_eq!(
        got_before, want_before,
        "{SMOKE}: before the split the captive Neovim's windows hold {got_before:?}, not \
         {want_before:?} (both sorted). No preview scratch means no preview was bound — the \
         palette dispatched nothing or {PREVIEW_QUERY:?} matched no row. A SINGLE entry means \
         the `<C-w>v` split never happened. The control below assumes exactly two side-by-side \
         panes with the preview in the RIGHT one."
    );

    // --- Assertion 5 (precondition): the preview alone, so the Edit leg must split --
    let want_alone = vec![preview_name.clone()];
    let got_alone = read_window_buffer_names(&wins_alone, SMOKE);
    assert_eq!(
        got_alone, want_alone,
        "{SMOKE}: with the other file's pane closed the captive Neovim's windows hold \
         {got_alone:?}, not the preview alone. {got_before:?} again means `<C-w>c` closed \
         nothing, so the Edit leg below would reuse that pane and create no view, and the sample \
         would prove nothing. The other file alone means `<C-w>h` never left the preview and the \
         close took the preview's pane instead."
    );

    // --- Assertion 6 (precondition): the preview's pane split, the preview kept --
    let want_after = {
        let mut want = vec![preview_name.clone(), PICKOVER_SOURCE_FILE.to_string()];
        want.sort();
        want
    };
    let got_after = read_window_buffer_names(&wins_after, SMOKE);
    let has_preview = got_after.contains(&preview_name);
    let after_verdict = if got_after == want_alone {
        "the preview alone, as before the leg: Edit in Another Pane did nothing, so no view was \
         created and the sample proves nothing — check `edit_press`'s preview gate and the shell's \
         no-target refusal, and that EDIT_QUERY still selects the other-pane row"
    } else if !has_preview && got_after.len() == 1 {
        "ONE window and NO preview: the in-place Edit Source replaced the preview instead of \
         splitting, so there is no preview left to observe"
    } else if !has_preview {
        "NO preview window: the split lost it on Neovim's side, which is a different defect from \
         a blank view"
    } else {
        "no split of the preview's pane as expected: an unexpected window set"
    };
    assert_eq!(
        got_after, want_after,
        "{SMOKE}: after Edit in Another Pane the captive Neovim's windows hold {got_after:?}, not \
         {want_after:?} (both sorted): {after_verdict}."
    );

    // Assertions 7 and 8 count the heading's ink in each half of the pane area, below the strips
    // and above the cmdline strip.
    let (area_x, area_y, area_w, _) = preview_theme_pane_area();
    let (_, band_y1) = preview_theme_band_rows();
    let strip_h = smoke_strip_layout(&cell_metrics_for_smoke()).height;
    let pane_mid_x = pixel_index(area_x + area_w / 2.0, "the pane area's horizontal midpoint");
    let below_strip = pixel_index(area_y + strip_h, "the first row below the strips");
    let left_half = SampleRect {
        x0: pixel_index(area_x, "the pane area's left edge"),
        x1: pane_mid_x,
        y0: below_strip,
        y1: band_y1,
    };
    let right_half = SampleRect {
        x0: pane_mid_x,
        x1: control.width,
        ..left_half
    };
    let ink = |capture: &Capture| {
        (
            capture.count_exactly(left_half, heading_ink),
            capture.count_exactly(right_half, heading_ink),
        )
    };

    // --- Assertion 7 (paired control): the opening view rendered the document --
    let (control_left, control_right) = ink(&control);
    eprintln!(
        "{SMOKE} readings: control ink, left half {left_half:?} {control_left}, right half \
         {right_half:?} {control_right}"
    );
    assert!(
        control_right >= PICKOVER_CONTROL_MIN_INK_PX && control_left == 0,
        "{SMOKE}: in {CONTROL_LABEL}, the right half of the pane area {right_half:?} carries \
         {control_right} pixels of the seeded heading ink {heading_ink:?} (needs at \
         least {PICKOVER_CONTROL_MIN_INK_PX}) and the left half {left_half:?} {control_left} \
         (needs none). This is the CONTROL, taken in the view the preview opened with, before any \
         split, so the sample below would prove nothing whatever it read. Little ink on the right \
         and none on the left: the cold open drew no document. Ink on the left: the preview \
         landed in the left pane, or something besides the preview paints that exact colour, \
         such as an editor's level-1 heading, which the seed colours as it does the \
         page's (PICKOVER_OTHER_HEADING is level 2 for that reason), and the halves cannot be \
         trusted to tell the preview apart. Capture kept at {}.",
        control_png.display()
    );

    // --- Assertion 8: the view created by the split renders it --
    let (sample_left, sample_right) = ink(&sample);
    eprintln!("{SMOKE} readings: sample ink, left half {sample_left}, right half {sample_right}");
    assert!(
        sample_right >= PICKOVER_CONTROL_MIN_INK_PX,
        "{SMOKE}: in {SAMPLE_LABEL}, the right half of the pane area {right_half:?} carries \
         {sample_right} pixels of the seeded heading ink (needs at least \
         {PICKOVER_CONTROL_MIN_INK_PX}), against the control's {control_right}; the left half, \
         now the source's editor, carries {sample_left}. The control passed, so the document \
         rendered before the split and this is the view the split created.\n\
         Zero ink is the named reading — measured so with the pin removed: GTK's `gtk-xft-dpi` is \
         unset, which it is wherever no portal answers, and WebKitGTK laid the new view's page \
         out at a 0×0 viewport because its host was not yet allocated when it first rendered, so \
         the view's background shows and no document does. Check that the app's `gtk-xft-dpi` \
         pin in crates/wolf-gnome/src/app.rs still runs before any preview view exists; an empty \
         document reads the same, but the control drew this source. The left half's count is \
         the source's editor drawing its own `h1` in the seeded white, so it cannot say where \
         the preview went. Captures kept at {} and {}.",
        control_png.display(),
        sample_png.display()
    );

    // --- Assertion 9 (non-vacuity): the pin is what rendered it ----------------
    // Last, so removing the pin still reaches assertion 8's own red.
    let log_path = runtime_dir.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&log_path).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: could not read the cage log {}: {e}. `cage_command` sends the app's stderr \
             there, so this smoke cannot say whether the dpi pin ran.",
            log_path.display()
        )
    });
    assert!(
        log.contains(DPI_PIN_STDERR_PREFIX),
        "{SMOKE}: the cage log {} carries no {DPI_PIN_STDERR_PREFIX:?} line, so the app's \
         `gtk-xft-dpi` pin did NOT fire: GTK came up with a dpi already set, and assertion 8's \
         green is that dpi's doing, not the pin's — the smoke would pass with the pin deleted. \
         Find where the dpi came from: a portal on the cage's bus (assertion 2 should have \
         caught it), a `gtk-xft-dpi` in SMOKE_GTK_SETTINGS_INI (guard check 15), a user \
         settings.ini under XDG_CONFIG_HOME (guard check 16), or GTK's compiled-in sysconfdir \
         gtk-4.0/settings.ini, which nothing in this harness replaces. If the app's line was \
         renamed instead, re-type DPI_PIN_STDERR_PREFIX from crates/wolf-gnome/src/app.rs.",
        log_path.display()
    );
}

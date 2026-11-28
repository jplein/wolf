//! The geometry-log smoke: one cage, the app launched once with `WOLF_GEOMETRY_LOG` removed and
//! once with it on, the lines it writes read from the cage log.

use super::*;

use wolf_gnome::window::{GEOMETRY_LOG_ENV, GEOMETRY_LOG_PREFIX};

/// The line [`GEOMETRY_LOG_SCENARIO`] writes to stderr once the first launch has quit. Every
/// cage-log line before it belongs to the launch with the variable removed.
const GL_OFF_MARKER: &str = "GL_OFF_DONE";

/// The line [`GEOMETRY_LOG_SCENARIO`] writes to stderr once the second launch is ready and
/// settled, before its quit. The geometry lines before it and after [`GL_OFF_MARKER`] are
/// the window's own layout; those after it are teardown, which this smoke does not judge.
const GL_ON_MARKER: &str = "GL_ON_READY";

/// The GEOMETRY-LOG scenario, run as one `sh -c` string inside one `cage`: two launches in
/// the same cwd, the first with the variable removed and the second with it set to `1`.
///
/// The variable is removed and set on lines of their own, never as a prefix of the launch
/// line, because `every_launch_waits_for_readiness_before_its_first_input` recognises only
/// the bare `"$WOLF_BIN" &` shape. Removing it for the first launch keeps a developer's
/// exported `WOLF_GEOMETRY_LOG=1`, which `cage_command` passes through, out of the half that
/// must log nothing.
///
/// ## Exit codes
///
/// | code | meaning |
/// | --- | --- |
/// | `11` | the first launch died before it was ready for input |
/// | `12` | the second launch died before it was ready for input |
///
/// The prelude adds its 40, and `quit_app` its 241 and 242. All lie outside every
/// `exit_bands!` band, so this scenario declares none.
const GEOMETRY_LOG_SCENARIO: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
SETTLE=1.0

cleanup() {
    set +e
    if [ -n "${app_pid:-}" ]; then
        kill "$app_pid" 2>/dev/null
        wait "$app_pid" 2>/dev/null
    fi
}
trap cleanup EXIT INT TERM HUP

# Launch 1: the variable removed, so the app must write no geometry line at all.
unset WOLF_GEOMETRY_LOG
"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome geometry-log smoke, log off"
quit_app "wolf-gnome geometry-log smoke, log off"
echo "$GL_OFF_MARKER" >&2

# Launch 2: the variable on. The settle lets the layout reach its idle bounds first.
export WOLF_GEOMETRY_LOG=1
"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 12 "wolf-gnome geometry-log smoke, log on"
sleep "$SETTLE"
echo "$GL_ON_MARKER" >&2
quit_app "wolf-gnome geometry-log smoke, log on"
exit 0
"#;

/// One widget's bounds in a geometry line: `x, y, w, h` in window coordinates.
type GeometryBounds = [f64; 4];

/// One parsed geometry line: the window's id and each widget's bounds, `None` where the
/// line reads `none`.
#[derive(Debug)]
struct GeometryLine {
    /// The `window=` field.
    window: u16,
    /// The `header=` field.
    header: Option<GeometryBounds>,
    /// The `tab-bar=` field.
    tab_bar: Option<GeometryBounds>,
    /// The `overlay=` field.
    overlay: Option<GeometryBounds>,
}

/// Parses one `<r>` field: `none`, or four comma-separated finite numbers.
fn parse_geometry_bounds(raw: &str) -> Result<Option<GeometryBounds>, String> {
    if raw == "none" {
        return Ok(None);
    }
    let values: Vec<f64> = raw
        .split(',')
        .map(|part| {
            part.parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| format!("{part:?} in {raw:?} is not a finite number"))
        })
        .collect::<Result<_, _>>()?;
    let [x, y, w, h] = values[..] else {
        return Err(format!(
            "{raw:?} has {} fields, not the four x,y,w,h",
            values.len()
        ));
    };
    Ok(Some([x, y, w, h]))
}

/// Parses a cage-log line that starts with [`GEOMETRY_LOG_PREFIX`]: after it, exactly the
/// four space-separated fields `window=`, `header=`, `tab-bar=` and `overlay=`, in that order.
fn parse_geometry_line(line: &str) -> Result<GeometryLine, String> {
    let body = line
        .strip_prefix(GEOMETRY_LOG_PREFIX)
        .ok_or_else(|| format!("it does not start with {GEOMETRY_LOG_PREFIX:?}"))?;
    let fields: Vec<&str> = body.split_whitespace().collect();
    let [window, header, tab_bar, overlay] = fields[..] else {
        return Err(format!(
            "it has {} fields after the prefix, not the four window=, header=, tab-bar=, \
             overlay=",
            fields.len()
        ));
    };
    let value = |field: &'static str, token: &str| -> Result<String, String> {
        token
            .strip_prefix(field)
            .map(str::to_owned)
            .ok_or_else(|| format!("{token:?} is not the {field} field"))
    };
    let window = value("window=", window)?;
    Ok(GeometryLine {
        window: window
            .parse::<u16>()
            .map_err(|e| format!("window={window:?} is not a window id ({e})"))?,
        header: parse_geometry_bounds(&value("header=", header)?)?,
        tab_bar: parse_geometry_bounds(&value("tab-bar=", tab_bar)?)?,
        overlay: parse_geometry_bounds(&value("overlay=", overlay)?)?,
    })
}

/// The app's geometry log, off and then on, read from its stderr in the cage log.
///
/// ## What it proves
///
/// The log is a diagnostic, so its two duties are to stay silent unless asked and, when
/// asked, to report the bounds a layout change would move. The second launch's last line
/// before the app is idle is also the mechanical check on [`OVERLAY_ORIGIN_X_EXPECTED`] and
/// [`OVERLAY_ORIGIN_Y_EXPECTED`]: a layout change that moves the pane area fails here, with
/// the new bounds in the failure, rather than as a misaimed click in some pointer smoke.
///
/// ## The premise
///
/// G4 rests on `compute_bounds` against the window placing the overlay at the two
/// constants over the rest of the [`CAGE_OUTPUT_W_EXPECTED`] x [`CAGE_OUTPUT_H_EXPECTED`]
/// output at one tab, which the constants' doc records from the same log.
///
/// ## Assertions
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition |
/// | 2 | each marker is one whole line of the cage log, [`GL_OFF_MARKER`] before [`GL_ON_MARKER`] | precondition |
/// | G1 | before [`GL_OFF_MARKER`], no line starts with [`GEOMETRY_LOG_PREFIX`] | **discriminator** |
/// | G2 | between the markers, at least one such line, and every one parses | **discriminator** |
/// | G3 | no two consecutive lines of G2 are identical | **discriminator** |
/// | G4 | the last line of G2 has `overlay=` at the overlay constants over the rest of the output | **discriminator** |
#[test]
fn the_geometry_log_prints_only_when_asked_under_cage() {
    const SMOKE: &str = "the_geometry_log_prints_only_when_asked_under_cage";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");
    // No fixtures: nothing is read from the screen.
    let cwd = make_temp_cwd();

    // --- Assertion 1 (precondition): both launches ran to completion ------------
    let status = cage_command(GEOMETRY_LOG_SCENARIO, &cwd, &runtime_dir)
        .env("WOLF_BIN", bin)
        .env("GL_OFF_MARKER", GL_OFF_MARKER)
        .env("GL_ON_MARKER", GL_ON_MARKER)
        .status()
        .expect("failed to spawn `cage` for the headless geometry-log scenario");
    assert!(
        status.success(),
        "{SMOKE}: the cage geometry-log scenario exited unsuccessfully ({status}). Exit 11: the \
         launch with {GEOMETRY_LOG_ENV} removed died before it was ready for input. Exit 12: the \
         launch with it on died before it was ready, which with exit 11 absent points at the \
         log's own wiring in `window::build`. Exit 40: an app never wrote its ready file. \
         {QUIT_APP_EXITS}"
    );

    let log_path = runtime_dir.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&log_path).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: could not read the cage log {}: {e}. `cage_command` sends the app's stderr \
             there, so this smoke cannot see what the geometry log wrote.",
            log_path.display()
        )
    });
    let lines: Vec<&str> = log.lines().collect();

    // --- Assertion 2 (precondition): the markers split the log ------------------
    let marker_at =
        |marker: &str| -> Vec<usize> { (0..lines.len()).filter(|&i| lines[i] == marker).collect() };
    let off_at = marker_at(GL_OFF_MARKER);
    let on_at = marker_at(GL_ON_MARKER);
    let (off, on) = match (off_at.as_slice(), on_at.as_slice()) {
        (&[off], &[on]) if off < on => (off, on),
        _ => panic!(
            "{SMOKE}: the cage log {} carries {GL_OFF_MARKER:?} at lines {off_at:?} and \
             {GL_ON_MARKER:?} at lines {on_at:?} (0-based), not each once with the first before \
             the second. The scenario echoes each once to stderr, so a missing marker after a \
             clean exit means the scenario lost its echo or the log is not the cage's stderr.",
            log_path.display()
        ),
    };
    let is_geometry = |line: &&str| line.starts_with(GEOMETRY_LOG_PREFIX);

    // --- G1 (discriminator): nothing logged with the variable removed -----------
    let leaked: Vec<&str> = lines[..off].iter().copied().filter(is_geometry).collect();
    assert!(
        leaked.is_empty(),
        "{SMOKE}: G1: the launch with {GEOMETRY_LOG_ENV} removed wrote {} line(s) starting with \
         {GEOMETRY_LOG_PREFIX:?}, so the log is wired whatever the variable says: check that \
         `window::build` gates `wire_geometry_log` on `frame_stats::is_enabled` of the \
         variable. Lines: {leaked:#?}",
        leaked.len()
    );

    // --- G2 (discriminator): the launch with it on logged, and every line parses -
    let logged: Vec<&str> = lines[off + 1..on]
        .iter()
        .copied()
        .filter(is_geometry)
        .collect();
    assert!(
        !logged.is_empty(),
        "{SMOKE}: G2: the launch with {GEOMETRY_LOG_ENV}=1 wrote no line starting with \
         {GEOMETRY_LOG_PREFIX:?} before it was idle, so the log never fired. Either \
         `window::build` does not wire it when the variable is on, or its tick callback never \
         ran or wrote somewhere other than stderr. Cage log lines between the markers: {:#?}",
        &lines[off + 1..on]
    );
    let parsed: Vec<GeometryLine> = logged
        .iter()
        .map(|line| {
            parse_geometry_line(line).unwrap_or_else(|why| {
                panic!(
                    "{SMOKE}: G2: the geometry line {line:?} does not parse: {why}. The format is \
                     `GEOMETRY_LOG_PREFIX window=<id> header=<r> tab-bar=<r> overlay=<r>`, each \
                     <r> `x,y,w,h` or `none`, as `window::GEOMETRY_LOG_PREFIX`'s doc gives it."
                )
            })
        })
        .collect();

    // --- G3 (discriminator): a line is written only when it changes -------------
    let repeats: Vec<(&str, &str)> = logged
        .windows(2)
        .filter(|pair| pair[0] == pair[1])
        .map(|pair| (pair[0], pair[1]))
        .collect();
    assert!(
        repeats.is_empty(),
        "{SMOKE}: G3: {} pair(s) of consecutive geometry lines are identical, of {} lines in \
         all, so the log writes on every tick rather than when the bounds change, and a \
         diagnosis would drown in repeats. Check the last-line comparison in \
         `window::wire_geometry_log`. First repeat: {:?}",
        repeats.len(),
        logged.len(),
        repeats.first()
    );

    // --- G4 (discriminator): the idle overlay sits where the constants say ------
    let last = parsed
        .last()
        .expect("G2 established at least one parsed line");
    let last_line = logged.last().expect("G2 established at least one line");
    eprintln!("{SMOKE} readings: last geometry line before idle: {last_line}");
    let want: GeometryBounds = [
        OVERLAY_ORIGIN_X_EXPECTED,
        OVERLAY_ORIGIN_Y_EXPECTED,
        exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED") - OVERLAY_ORIGIN_X_EXPECTED,
        exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED") - OVERLAY_ORIGIN_Y_EXPECTED,
    ];
    assert_eq!(
        last.overlay,
        Some(want),
        "{SMOKE}: G4: the last geometry line before the app was idle, {last_line:?}, puts the \
         overlay of window {} at {:?}, not at {want:?}: OVERLAY_ORIGIN_X_EXPECTED and \
         OVERLAY_ORIGIN_Y_EXPECTED over the rest of the {CAGE_OUTPUT_W_EXPECTED}x\
         {CAGE_OUTPUT_H_EXPECTED} output. `none` means the log measures no overlay. An origin of \
         x 0 means it measures a widget that starts at the window's left edge, not the overlay. \
         Any other value is a layout change that moved the pane area, and every smoke deriving a \
         click from those constants would aim it at the old place: re-measure them from this \
         line (header {:?}, tab bar {:?}) rather than adjusting one.",
        last.window,
        last.overlay,
        last.header,
        last.tab_bar
    );
}

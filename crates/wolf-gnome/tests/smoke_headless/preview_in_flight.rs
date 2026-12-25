//! A preview pane's body pushed while its full load is in flight, and an edit with no load in
//! flight. [`a_body_pushed_during_a_full_load_shows_once_the_load_finishes_under_cage`] holds the
//! overlap open by stopping the app's web process across a source switch and an edit, and reads
//! the page once the load has finished. It then ends that process during a load and reads whether
//! the next load still runs. [`an_edit_beside_a_scrolled_preview_keeps_its_scroll_under_cage`]
//! edits beside a scrolled preview, and reads the scroll the quit saves.
//!
//! ## The legs
//!
//! | ID | assertion | kind |
//! | --- | --- | --- |
//! | IF0 | exactly one web process descends from the app (exit code) | premise |
//! | IF1 | capture A's page band reads [`IF_OCR_SWITCHED`] | premise |
//! | IF2 | capture A's page band reads [`IF_OCR_EDIT`] | behaviour |
//! | IF3 | capture C's page band reads [`IF_OCR_AFTER_END`] | behaviour |
//! | IF5 | the readback after the wheel landed (exit code) | premise |
//! | IF4 | the frozen state's preview of [`IF_LONG_FILE`] saves a scroll in [`IF_SCROLL_RANGE`] | behaviour |

use super::extras::EXTRAS_HELPERS;
use super::pane_drag::DragModel;
use super::pointer::SCROLL_AXIS_VALUE;
use super::preview_margins::check;
use super::*;

/// The in-flight smoke's file previewed first. Its heading is no asserted term.
pub(crate) const IF_FIRST_FILE: &str = "ifa.md";

/// The in-flight smoke's file the preview switches to while the web process is stopped.
pub(crate) const IF_SECOND_FILE: &str = "ifb.md";

/// The in-flight smoke's file previewed after the web process was ended mid-load.
pub(crate) const IF_THIRD_FILE: &str = "ifc.md";

/// [`IF_SECOND_FILE`]'s heading, lowercased as OCR is read.
pub(crate) const IF_OCR_SWITCHED: &str = "gondola";

/// The heading the edit inserts at the top of [`IF_SECOND_FILE`], lowercased as OCR is read. No
/// fixture carries it, so only the pushed body can put it on the page.
pub(crate) const IF_OCR_EDIT: &str = "tortoise";

/// The heading the edit inserts, as typed: [`IF_OCR_EDIT`] capitalised, as the fixtures' are.
const IF_EDIT_HEADING: &str = "Tortoise";

/// [`IF_THIRD_FILE`]'s heading, lowercased as OCR is read.
pub(crate) const IF_OCR_AFTER_END: &str = "pumpkin";

/// What each of [`IF_BODY`]'s own exit codes means, for failure messages.
const IF_CODES: &str = "Exit 11: the app died before it was ready for input; exit 40: it never \
     became ready. Exit 16: the walk from the app's pid found no web process or more than one, \
     so there was no one process to stop. Exit 17: the web process found before the switch was \
     gone before the second stop.";

/// Body of [`a_body_pushed_during_a_full_load_shows_once_the_load_finishes_under_cage`].
///
/// The web process is every descendant of the app whose `comm` is `WebKitWebProces`, `comm`
/// being cut at 15 characters. The walk follows descendants rather than children because under
/// WebKit's sandbox the web process is a grandchild, under `bwrap`. The scenario writes the pids
/// it found to `$IF_PROCS`, and the stop's and the continue's times to `$IF_TIMES`.
///
/// ## Exit codes
///
/// | code | meaning |
/// | --- | --- |
/// | `11` | the app died before it was ready for input |
/// | `16` | the walk found no web process or more than one |
/// | `17` | that web process was gone before the second stop |
const IF_BODY: &str = r#"
set -eu

# SETTLE is the settle between steps.
SETTLE=1.0
# A cold preview open, a new web process included, and its page's layout; see preview.rs.
PREVIEW_SETTLE=3.0
# The stopped load's commit and finish once the process runs again, and what follows them.
LOAD_SETTLE=2.0

web_pid=
cleanup() {
    set +e
    if [ -n "$web_pid" ]; then
        kill -CONT "$web_pid" 2>/dev/null
    fi
    if [ -n "${app_pid:-}" ]; then
        kill "$app_pid" 2>/dev/null
        wait "$app_pid" 2>/dev/null
    fi
}
trap cleanup EXIT INT TERM HUP

ex() {
    wtype -- ":$1"
    wtype -k Return
}

# Every WebKitWebProces descending from the app, one pid per line, into $IF_PROCS.
web_processes() {
    ps -e -o pid=,ppid=,comm= | awk -v root="$app_pid" '
        { pid[NR] = $1; ppid[NR] = $2; comm[NR] = $3 }
        END {
            seen[root] = 1
            grew = 1
            while (grew) {
                grew = 0
                for (i = 1; i <= NR; i++) {
                    if (!(pid[i] in seen) && (ppid[i] in seen)) { seen[pid[i]] = 1; grew = 1 }
                }
            }
            for (i = 1; i <= NR; i++) {
                if (pid[i] != root && (pid[i] in seen) && comm[i] == "WebKitWebProces") print pid[i]
            }
        }' >"$IF_PROCS"
}

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome preview in-flight smoke"

# --- Step 1: the first file, previewed in another pane ----------------------------
# Core's other-pane preview leaves focus on the source, so every later :e lands in the editor.
ex "e $IF_FIRST"
sleep "$SETTLE"
ex "WolfPreviewInOtherPane"
sleep "$PREVIEW_SETTLE"

# --- Step 2: the second file in the editor; the preview still shows the first ------
ex "e $IF_SECOND"
sleep "$SETTLE"

# --- Steps 3 and 4: find the app's one web process, and stop it ----------------------
web_processes
if [ "$(wc -l <"$IF_PROCS")" -ne 1 ]; then
    echo "wolf-gnome preview in-flight smoke: not exactly one web process under the app:" >&2
    cat "$IF_PROCS" >&2
    exit 16
fi
found_pid=$(cat "$IF_PROCS")
web_pid=$found_pid
date +%s.%N >"$IF_TIMES"
kill -STOP "$web_pid"

# --- Step 5: the switch, whose full load the stopped process holds -----------------
ex "WolfPreviewInOtherPane"
sleep "$SETTLE"

# --- Step 6: an edit of the second file, pushed while that load is in flight --------
ex "call append(0, ['# $IF_EDIT_HEADING', ''])"
sleep "$SETTLE"

# --- Step 7: the process runs again, the load finishes, capture A -------------------
date +%s.%N >>"$IF_TIMES"
kill -CONT "$web_pid"
web_pid=
sleep "$LOAD_SETTLE"
grim "$OUT_PNG_A"

# --- Step 8: a full load whose web process ends, then the third file, capture C -----
ex "e $IF_FIRST"
sleep "$SETTLE"
if ! kill -STOP "$found_pid" 2>/dev/null; then
    echo "wolf-gnome preview in-flight smoke: web process $found_pid is gone before the second stop." >&2
    exit 17
fi
web_pid=$found_pid
ex "WolfPreviewInOtherPane"
sleep "$SETTLE"
kill -KILL "$found_pid"
web_pid=
sleep "$SETTLE"
ex "e $IF_THIRD"
sleep "$SETTLE"
ex "WolfPreviewInOtherPane"
sleep "$PREVIEW_SETTLE"
grim "$OUT_PNG_C"

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

/// How far below the preview pane's strip its page band starts, clearing the strip's bottom row.
const IF_PAGE_TOP_CLEARANCE_PX: f64 = 2.0;

/// How far right of the halves' boundary the page band starts: past the boundary's own column,
/// and short of the page's root padding, `editor_inset::EDITOR_PADDING_PX`, where its text
/// begins.
const IF_PAGE_LEFT_CLEARANCE_PX: f64 = 2.0;

/// The right pane's page of a two-pane split, below its strip: from
/// [`IF_PAGE_LEFT_CLEARANCE_PX`] right of the halves' boundary to [`BAND_X_INSET_PX`] inside the
/// output's right edge, down to [`BAND_BOTTOM_CLEARANCE_PX`] above its bottom edge. The editor
/// pane, which draws every heading as source text, lies left of it, and the strip, which names
/// the file, above it.
fn if_page_band() -> SampleRect {
    let model = DragModel::at_launch();
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
    let what = "the preview pane's page band";
    SampleRect {
        x0: pixel_index(model.mid_x + IF_PAGE_LEFT_CLEARANCE_PX, what),
        x1: pixel_index(output_w - BAND_X_INSET_PX, what),
        y0: pixel_index(model.y0 + model.strip_h + IF_PAGE_TOP_CLEARANCE_PX, what),
        y1: pixel_index(output_h - BAND_BOTTOM_CLEARANCE_PX, what),
    }
}

/// **A body core pushes while a preview's full load is in flight shows once that load finishes,
/// and a web process that ends during a load leaves the next load free to run.**
///
/// ## The scenario
///
/// One launch, typing with `wtype`. [`IF_BODY`] opens [`IF_FIRST_FILE`] and previews it in
/// another pane, opens [`IF_SECOND_FILE`] in the editor, finds the app's web process and stops
/// it with `SIGSTOP`. With it stopped, `:WolfPreviewInOtherPane` switches the preview to the
/// second file, and a heading of [`IF_OCR_EDIT`] is appended at the top of that file in its own
/// window, so core pushes the edit's body while the switch's load is in flight. `SIGCONT` lets
/// the load finish, and capture A follows a load settle.
///
/// Then the preview switches back to the first file with the process stopped again, and
/// `SIGKILL` ends it during that load. The preview switches to [`IF_THIRD_FILE`], whose load
/// starts a new web process, and capture C follows a cold-view settle.
///
/// Every reading is OCR of [`if_page_band`], the right pane's page below its strip.
///
/// ## Assertions
///
/// IF0 panics first. IF1 to IF3 are each evaluated and collected, and the test fails at the end
/// listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | IF0 | exactly one web process descends from the app (exit code) | premise |
/// | IF1 | capture A's band reads [`IF_OCR_SWITCHED`]: the switch's load committed | premise |
/// | IF2 | capture A's band reads [`IF_OCR_EDIT`]: the body pushed during that load shows | behaviour |
/// | IF3 | capture C's band reads [`IF_OCR_AFTER_END`]: the next load ran after the process ended | behaviour |
///
/// ## Premises
///
/// - A body patched into a view whose web process is stopped, after a `load_html` it has not
///   started, runs in the outgoing document once the process continues, and the load's commit
///   then shows its own older body. This is the overlap the stop holds open, measured on
///   WebKitGTK in `notes/preview-typing-path.md#gnome`.
/// - The main loop keeps running while the web process is stopped, so the keys and the pushed
///   body reach the pane. A stop under WebKit's three-second responsiveness mark ends with the
///   load finishing; the scenario writes its stop's length to `$IF_TIMES`.
/// - The web process keeps its pid across the preview's change of base, so one stop holds the
///   switch's load, and a `SIGKILL` during a load ends it with no `Finished`; the next load
///   starts a new web process.
/// - Nothing wakes the tab between the load's finish and capture A: the page's scroll report
///   records a scroll and fires no wake.
#[test]
fn a_body_pushed_during_a_full_load_shows_once_the_load_finishes_under_cage() {
    const SMOKE: &str = "a_body_pushed_during_a_full_load_shows_once_the_load_finishes_under_cage";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    let cwd = make_temp_cwd();
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (
                IF_FIRST_FILE,
                "# Sparrow\n\nA short paragraph of prose under the first heading.",
            ),
            (
                IF_SECOND_FILE,
                "# Gondola\n\nA short paragraph of prose under the second heading.",
            ),
            (
                IF_THIRD_FILE,
                "# Pumpkin\n\nA short paragraph of prose under the third heading.",
            ),
        ],
    );

    let png_a = runtime_dir.join("wolf_gnome_if_a.png");
    let png_c = runtime_dir.join("wolf_gnome_if_c.png");
    let band_a = runtime_dir.join("wolf_gnome_if_a_band.png");
    let band_c = runtime_dir.join("wolf_gnome_if_c_band.png");
    let procs = runtime_dir.join("wolf_gnome_if_procs.txt");
    let times = runtime_dir.join("wolf_gnome_if_times.txt");
    for path in [&png_a, &png_c, &band_a, &band_c, &procs, &times] {
        clear_evidence(path, SMOKE);
    }

    let status = cage_command(IF_BODY, &cwd, &runtime_dir)
        .env("WOLF_BIN", bin)
        .env("IF_FIRST", IF_FIRST_FILE)
        .env("IF_SECOND", IF_SECOND_FILE)
        .env("IF_THIRD", IF_THIRD_FILE)
        .env("IF_EDIT_HEADING", IF_EDIT_HEADING)
        .env("IF_PROCS", &procs)
        .env("IF_TIMES", &times)
        .env("OUT_PNG_A", &png_a)
        .env("OUT_PNG_C", &png_c)
        .status()
        .expect("failed to spawn `cage` for the headless preview in-flight scenario");

    let read = |path: &PathBuf| std::fs::read_to_string(path).unwrap_or_default();
    let found = read(&procs);
    let stop_secs = {
        let stamps: Vec<f64> = read(&times)
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect();
        match stamps.as_slice() {
            [stop, cont] => Some(cont - stop),
            _ => None,
        }
    };
    eprintln!(
        "{SMOKE} readings: web processes under the app {:?}; the stop lasted {stop_secs:?} s",
        found.split_whitespace().collect::<Vec<_>>()
    );

    // --- IF0 (premise): one web process to stop -----------------------------------------
    assert!(
        status.code() != Some(16),
        "{SMOKE}: IF0: the walk from the app's pid found the web processes {found:?}, not \
         exactly one, so the smoke had no one process to stop. None means WebKit runs no \
         process under the app, or names it otherwise; several mean it runs more than one, \
         and the stop would hold another view's load. Kept at {}.",
        procs.display()
    );
    assert!(
        status.success(),
        "{SMOKE}: the scenario exited {status}, so not every capture was taken. {IF_CODES} \
         Any other status is `wtype`, `kill` or `grim` failing under `set -eu`."
    );

    let band = if_page_band();
    let text_a = ocr_band_to_lowercase(&png_a, band, &band_a, SMOKE);
    let text_c = ocr_band_to_lowercase(&png_c, band, &band_c, SMOKE);
    eprintln!("{SMOKE} readings: capture A's band reads {text_a:?}; capture C's reads {text_c:?}");

    // --- IF1 to IF3, collected ----------------------------------------------------------
    let mut failures = Vec::new();
    check(
        &mut failures,
        "IF1",
        text_a.contains(IF_OCR_SWITCHED),
        || {
            format!(
                "capture A's page band reads {text_a:?}, without {IF_OCR_SWITCHED:?}, the second \
                 file's heading, so the switch's load never committed after the stop: the page \
                 still shows the first file, or nothing. IF2 then reads nothing about a held body."
            )
        },
    );
    check(&mut failures, "IF2", text_a.contains(IF_OCR_EDIT), || {
        format!(
            "capture A's page band reads {text_a:?}, without {IF_OCR_EDIT:?}, the heading the \
                 edit pushed while the switch's load was in flight, so the page shows a body \
                 older than core's latest after that load finished."
        )
    });
    check(
        &mut failures,
        "IF3",
        text_c.contains(IF_OCR_AFTER_END),
        || {
            format!(
                "capture C's page band reads {text_c:?}, without {IF_OCR_AFTER_END:?}, the third \
                 file's heading, so after a web process ended during a load the next preview \
                 load did not reach the page."
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of IF1 to IF3 failed. Captures kept at {} and {}, their bands at {} and {}.\n{}",
        failures.len(),
        png_a.display(),
        png_c.display(),
        band_a.display(),
        band_c.display(),
        failures.join("\n")
    );
}

/// The scroll smoke's long Markdown source. Nothing is OCRed, so it has no
/// `RELAUNCH_FIXTURE_NAMES` row.
pub(crate) const IF_LONG_FILE: &str = "ifs.md";

/// How many paragraphs [`IF_LONG_FILE`] holds: a page several viewports tall, as `extras.rs`'s
/// preview scroll smoke has with as many, so [`IF_WHEEL_DETENTS`] scroll it well inside
/// [`IF_SCROLL_RANGE`].
const IF_PARAGRAPHS: usize = 160;

/// How many wheel detents the scroll smoke sends over the preview's page.
const IF_WHEEL_DETENTS: usize = 10;

/// The range the saved scroll must fall in: off both ends, so a page reloaded at its top, which
/// saves about 0, and one clamped to its end are told apart from the one the wheel left.
const IF_SCROLL_RANGE: std::ops::RangeInclusive<f64> = 0.05..=0.95;

/// The body of [`IF_LONG_FILE`]: [`IF_PARAGRAPHS`] numbered paragraphs.
fn if_long_body() -> String {
    (1..=IF_PARAGRAPHS)
        .map(|n| format!("Paragraph {n:03} of the in-flight scroll fixture, ordinary prose."))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// What each of [`IF_SCROLL_BODY`]'s exit codes means, for failure messages.
const IF_SCROLL_CODES: &str = "Exit 18: Neovim did not answer after the wheel, so keys went to \
     the web view. Exit 19: no wolf.sqlite to freeze after the quit.";

/// Body of [`an_edit_beside_a_scrolled_preview_keeps_its_scroll_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and 40
///
/// | code | meaning |
/// | --- | --- |
/// | `18` | Neovim did not answer after the wheel |
/// | `19` | no `wolf.sqlite` to freeze after the quit |
const IF_SCROLL_BODY: &str = r#"
# A cold preview open, and the page's own layout; see PREVIEW_SETTLE in preview.rs.
PREVIEW_SETTLE=3.0
# The wheel's scroll, smooth or not, and the page's report of it; see PS_BODY.
SCROLL_SETTLE=2.0
# The edit's push, its update of the page, and the page's report of its scroll.
EDIT_SETTLE=2.0

# --- The long file, previewed in another pane, then wheeled down ------------------------
nvim_ex "e $IF_SOURCE"
nvim_ex "WolfPreviewInOtherPane"
sleep "$PREVIEW_SETTLE"
hsend motion "$IF_PAGE_X" "$IF_PAGE_Y"
detents=0
while [ "$detents" -lt "$IF_DETENTS" ]; do
    hstep axis "$IF_AXIS_VALUE" 1
    detents=$((detents + 1))
done
sleep "$SCROLL_SETTLE"
wtype -- ":call writefile([bufname('%')], '$IF_READ')"
wtype -k Return
wait_file "$IF_READ" || exit 18

# --- An edit in the editor pane, with no load in flight, then the quit -------------------
nvim_ex "call append('$', ['', 'An appended paragraph of prose.'])"
sleep "$EDIT_SETTLE"
nvim_ex "w"
quit_app "wolf-gnome preview in-flight scroll smoke"
freeze_or_exit "$IF_STATE" 19

hsend quit
exit 0
"#;

/// **An edit beside a scrolled preview, with no load in flight, keeps the page's scroll.**
///
/// ## The scenario
///
/// One launch through [`pointer_command`]. [`IF_SCROLL_BODY`] opens [`IF_LONG_FILE`], previews
/// it in another pane, moves the pointer onto the right pane's page and wheels it
/// [`IF_WHEEL_DETENTS`] detents of [`SCROLL_AXIS_VALUE`]. A readback shows the keys still reach
/// Neovim. Then it appends a paragraph to the file in the editor pane, long after the preview's
/// own load finished, writes it, ends the app with the prelude's `quit_app` and freezes the state.
///
/// ## Assertions
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | IF5 | the readback after the wheel landed (exit code) | premise |
/// | IF4 | the frozen preview of [`IF_LONG_FILE`] saves a scroll in [`IF_SCROLL_RANGE`] | behaviour |
///
/// ## Premises
///
/// - A full load of the edited page leaves it at its top, whose `load` report saves about 0,
///   while an in-place update keeps the scroll the wheel left. A save near 0 with IF5 green is
///   the edit's full load.
/// - [`IF_WHEEL_DETENTS`] detents over the page leave it inside [`IF_SCROLL_RANGE`], as they do
///   for `extras.rs`'s preview scroll smoke over a page as long.
#[test]
fn an_edit_beside_a_scrolled_preview_keeps_its_scroll_under_cage() {
    const SMOKE: &str = "an_edit_beside_a_scrolled_preview_keeps_its_scroll_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let body = if_long_body();
    write_relaunch_fixtures(SMOKE, &cwd, &[(IF_LONG_FILE, body.as_str())]);

    let read = runtime_dir.join("wolf_gnome_if_scroll_read.txt");
    let out_png = runtime_dir.join("wolf_gnome_if_scroll.png");
    for path in [&read, &out_png] {
        clear_evidence(path, SMOKE);
    }
    let state = frozen_state_dir(&runtime_dir, "wolf_gnome_if_scroll_state", SMOKE);

    let model = DragModel::at_launch();
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let page = (
        pixel_target((model.mid_x + output_w) / 2.0, "the page point's x"),
        pixel_target(model.y0 + model.h() / 2.0, "the page point's y"),
    );

    let script = format!("{EXTRAS_HELPERS}\n{IF_SCROLL_BODY}");
    let status = pointer_command(&script, &cwd, &runtime_dir, &out_png)
        .env("IF_SOURCE", IF_LONG_FILE)
        .env("IF_DETENTS", IF_WHEEL_DETENTS.to_string())
        .env("IF_AXIS_VALUE", SCROLL_AXIS_VALUE)
        .env("IF_PAGE_X", page.0.to_string())
        .env("IF_PAGE_Y", page.1.to_string())
        .env("IF_READ", &read)
        .env("IF_STATE", &state)
        .env("STATE_SRC", smoke_state_dir(&cwd))
        .status()
        .expect("failed to spawn `cage` for the headless preview in-flight scroll scenario");

    // --- IF5 (premise) and the run's own status -----------------------------------------
    assert!(
        status.code() != Some(18),
        "{SMOKE}: IF5: the readback {} after the wheel never appeared, so keys no longer reach \
         Neovim after a wheel over the preview, and the edit never ran.",
        read.display()
    );
    if !status
        .code()
        .is_some_and(|code| IF_SCROLL_EXITS.contains(&code))
    {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }
    assert!(
        status.success(),
        "{SMOKE}: the scenario exited {status}. {IF_SCROLL_CODES} {QUIT_APP_EXITS}"
    );
    assert_inside_extents(
        SMOKE,
        "the page point",
        page,
        read_output_extents(&cwd, SMOKE),
    );

    // --- IF4: the edit left the page where the wheel put it -------------------------------
    let saved = frozen_window_state(&state, SMOKE, "the state frozen after the quit");
    assert_eq!(
        saved.windows.len(),
        1,
        "{SMOKE}: the frozen state holds {} windows, want the one this smoke opens. File: {}",
        saved.windows.len(),
        state.display()
    );
    let root = saved.windows[0]
        .tabs
        .first()
        .and_then(|tab| tab.content.root.as_ref());
    let previews: Vec<LeafFields<'_>> = root
        .map(|root| {
            root.panes()
                .into_iter()
                .map(pane_fields)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .filter(|leaf| {
            leaf.preview && Path::new(leaf.path).file_name() == Some(OsStr::new(IF_LONG_FILE))
        })
        .collect();
    let [preview] = previews.as_slice() else {
        panic!(
            "{SMOKE}: the frozen root {root:?} holds {} preview panes of {IF_LONG_FILE}, want \
             one beside its editor. None means `:WolfPreviewInOtherPane` bound no preview, so no \
             scroll was there to save. File: {}",
            previews.len(),
            state.display()
        )
    };
    let scroll = preview.scroll;
    eprintln!("{SMOKE} readings: the quit saved the preview's scroll as {scroll:?}");
    assert!(
        scroll.is_some_and(|s| IF_SCROLL_RANGE.contains(&s)),
        "{SMOKE}: IF4: the quit saved the preview's scroll as {scroll:?}, not a fraction in \
         {IF_SCROLL_RANGE:?}, after {IF_WHEEL_DETENTS} detents at {page:?} and an edit of the \
         source. About 0 means the page was back at its top when it last reported, as after a \
         full load. A value near 1 means the wheel reached the page's end, and None that the \
         page reported nothing. File: {}",
        state.display()
    );
}

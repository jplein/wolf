//! The tab-move smoke (`specs/application-state.md` §7, "Moving a tab between windows"): a tab
//! moved into a new window, back onto its first window's bar and onto a third window's bar
//! keeps its Neovim, its unsaved buffer, its drawer's shell, its preview's paint and the
//! `WOLF_SESSION_ID` its terminals carry, and an emptied window closes without asking. The saved
//! windows and tabs keep their planted IDs, the moved tab included.
//!
//! No move is a pointer drag. Under `cage` a refused Wayland drop is reported as an error, so
//! libadwaita returns the tab to its own bar rather than emitting `create-window`, and cage
//! shows one toplevel at a time, so no other window's bar is on screen to drop on. Each move
//! runs instead through libadwaita's own transfer path, `transfer_page` and an emitted
//! `create-window`, behind the `app.` action [`SMOKE_TAB_MOVE_ACTION`], which
//! [`SMOKE_TAB_MOVE_ENV`] arms. The scenario activates it with `gdbus` over the cage's private
//! session bus; the call returns once the action has run, and the action logs one
//! [`SMOKE_TAB_MOVE_PREFIX`] line to the app's stderr, which the cage log holds.
//!
//! Every observable is a readback a Neovim or a drawer's shell writes about itself, a count of
//! the app's live Neovims, the count of the app's windows on its session bus, the preview
//! region's ink in a capture, or the window state frozen after the quit. Nothing is OCR'd, so
//! no fixture name can satisfy an assertion.
//!
//! ## Exit codes
//!
//! | code | meaning |
//! | --- | --- |
//! | `40` | the app never wrote its ready file |
//! | `240` | the app's windows on its bus never reached the count a leg expects |
//! | `241`, `242` | `quit_app`'s: the app outlived the quit, or exited non-zero |
//! | `243` | the app died before it was ready for input |
//! | `244` | the launch did not run the planted tabs' three Neovims |
//! | `245` | a readback in F0 before the first move never appeared |
//! | `246` | the drawer's shell never wrote its readback |
//! | `247` | `org.gtk.Actions.List` failed, or lists no [`SMOKE_TAB_MOVE_ACTION`] |
//! | `248` | a move's `gdbus` call exited non-zero, or the app logged no further `moved` line |
//! | `249` | a readback after a move never appeared, or the write after leg 3 left F0 modified |
//! | `250` | the Neovim count was not three after a move or after `wolf` |
//! | `251` | `:WolfNewTab` in the new window gave no fourth Neovim, or its close kept it |
//! | `252` | `wolf` with F0's `WOLF_SESSION_ID` exited non-zero |
//! | `253` | F0's `BufEnter` autocommand never wrote the landed file |
//! | `254` | the app left no `wolf.sqlite` |
//! | `255` | `gdbus` is not on `PATH` |

use super::close_tab::READBACK_HELPERS;
use super::extras::{plant_window_state, planted_window, Evidence, EXTRAS_HELPERS};
use super::ink::channel_distance;
use super::open_folder::make_dir;
use super::preview_appearance::preview_theme_pane_area;
use super::recovery::with_nvim_pid_helper;
use super::terminal::{drawer_paned_at, drawer_strip_edges};
use super::*;
use wolf_core::app_state::{Tab, TabContent};
use wolf_gnome::coordinator::{
    SMOKE_TAB_MOVE_ACTION, SMOKE_TAB_MOVE_ENV, SMOKE_TAB_MOVE_PREFIX, SMOKE_TAB_MOVE_TO_NEW,
    SMOKE_TAB_MOVE_TO_NEXT,
};

/// The app's `GApplication` id, `app.rs`'s `APP_ID`, which is its name on the session bus.
pub(crate) const TM_APP_ID: &str = "org.wolf.Wolf";

/// The object path GIO exports the app's actions at, derived from [`TM_APP_ID`].
pub(crate) const TM_APP_PATH: &str = "/org/wolf/Wolf";

/// Window F's first tab's directory, F0's, a directory under `HOME`.
const TM_F0_DIR: &str = "tmalder";

/// Window F's second tab's directory, F1's.
const TM_F1_DIR: &str = "tmbeech";

/// Window K's one tab's directory, K0's, which also holds [`TM_LANDING_FILE`].
const TM_K0_DIR: &str = "tmcedar";

/// F0's document, shown in its edit pane and its preview pane.
const TM_DOC_FILE: &str = "tmnotes.md";

/// F0's document's body: a heading first, so the preview draws ink from its top, then enough
/// prose to fill the sampled band.
const TM_DOC_BODY: &str = "# Field notes from the ridge\n\n\
     The morning survey crossed the eastern slope before the fog lifted, counting every \
     marker along the old fence line and noting where the snow had bent the posts.\n\n\
     By noon the second team had reached the saddle, where the wind had scoured the ground \
     bare and the cairns stood exactly where the last season's map had put them.\n\n\
     The afternoon was spent on the north face, measuring the drifts against the poles that \
     were set in autumn, and the readings were written up by lamplight in the hut.\n\n\
     Nothing on the lower trail had moved, though the stream had cut a new channel below \
     the bridge and the crossing will need stones before the spring melt arrives.";

/// F1's file.
const TM_F1_FILE: &str = "tmbeechleaf.md";

/// K0's file.
const TM_K0_FILE: &str = "tmcedarleaf.md";

/// The file in K0's project that `wolf` opens with F0's `WOLF_SESSION_ID`. Its project is
/// K0's, so a request that loses the ID lands in K0, whose Neovim has no autocommand.
const TM_LANDING_FILE: &str = "tmlanding.md";

/// The unsaved line typed above F0's first line. The document never holds it, so a buffer
/// reloaded from disk does not read it back.
const TM_WORD: &str = "tamarack";

/// How many captures leg 2 takes of the moved preview, one `SETTLE` apart in the scenario; M2
/// passes on any of them, so a repaint that lands late still counts.
const TM_SHOTS: usize = 4;

/// The channel distance from the band's dominant colour past which a pixel is ink: well clear
/// of a blank band's compression noise, and well inside a glyph's contrast on either theme.
const TM_INK_DISTANCE: u8 = 64;

/// The fewest ink pixels the baseline's band must hold for M2 to mean anything: a heading and
/// four paragraphs of prose give thousands, a blank or missing page none.
const TM_BASELINE_INK_MIN: usize = 500;

/// The fraction of the baseline's ink a capture of the moved preview must reach for M2. A page
/// that repaints in its new window gives about the baseline; one that stays blank, or keeps
/// only its background, gives none. Half leaves room for antialiasing and a cursor's blink.
const TM_PREVIEW_INK_FRACTION: f64 = 0.5;

/// How far the sampled band stays inside the preview's page, top and bottom: below the
/// pane's own statusbar strip and above the drawer's handle.
const TM_BAND_INSET_Y_PX: f64 = 20.0;

/// What each of the scenario's exit codes means, for the failure message.
const TM_CODES: &str = "Exit 240: the app's windows on its bus never reached the count a leg \
     expects, two at launch, three once F0 is in N, two once it has left N. Three after leg 3 \
     means the emptied window stayed open; fewer means a window that still held a tab closed. \
     Exit 243: the app died before it was ready. Exit 244: the launch did not \
     restore F's two tabs and K's one as three Neovims. Exit 245: a readback typed into F0 \
     before the first move never appeared, so keys do not reach F, the front window. Exit 246: \
     the drawer's shell never wrote its readback: Ctrl+` opened no drawer, or <C-w>j did not \
     reach it. Exit 247: org.gtk.Actions.List failed or lists no smoke-move-tab action: the \
     action is not installed, or WOLF_SMOKE_TAB_MOVE did not arm it. Exit 248: a move's gdbus \
     call failed, or the app logged no further `moved` line: it refused the move. Exit 249: a \
     readback after a move never appeared, so keys reach no Neovim in the window that should \
     hold the tab, or the `:w` after leg 3 left F0 modified. Exit 250: the Neovim count was not \
     three after a move or a `wolf`, so a move started or shut down a Neovim. Exit 251: \
     :WolfNewTab gave no fourth Neovim, or :WolfCloseTab did not shut it down. Exit 252: `wolf` \
     with F0's WOLF_SESSION_ID exited non-zero. Exit 253: F0's BufEnter autocommand never \
     wrote the landed file, so the request did not reach F0's Neovim. Exit 254: the app left no \
     wolf.sqlite. Exit 255: gdbus is not on PATH; it comes from the dev shell's pkgs.glib. Exit \
     40: the app never wrote its ready file. Exit 241 or 242: the quit failed.";

/// The settings, teardown and helpers [`TM_BODY`] starts with.
///
/// `tm_shell <line>` types a line into a terminal's shell. `tm_move <target>` activates
/// [`SMOKE_TAB_MOVE_ACTION`] with `<target>` over the app's bus, exits 248 unless `gdbus` exits
/// 0 and the cage log gains one more `moved <target>` line, then settles. `tm_readback <path>`
/// has the focused Neovim write its pid, buffer path, `&modified` and first line to `<path>`.
/// `tm_windows <want> <moment>` waits for the app's bus to export `<want>` application windows,
/// and exits 240 if it never does.
const TM_PRELUDE: &str = r#"
set -eu

# FILE_TRIES and WAIT_INTERVAL are also `wait_nvim_count`'s budget, since it reads them.
WAIT_INTERVAL=0.2
SETTLE=1.0
DRAWER_SETTLE=2.0
FILE_TRIES=100
# A new window mapping, or an emptied one closing and handing cage's focus on.
MOVE_SETTLE=2.0

cleanup() {
    set +e
    if [ -n "${app_pid:-}" ]; then
        kill "$app_pid" 2>/dev/null
        wait "$app_pid" 2>/dev/null
    fi
}
trap cleanup EXIT INT TERM HUP

wait_file() {
    _wf_n=0
    while [ "$_wf_n" -lt "$FILE_TRIES" ]; do
        if [ -s "$1" ]; then
            return 0
        fi
        _wf_n=$((_wf_n + 1))
        sleep "$WAIT_INTERVAL"
    done
    return 1
}

tm_shell() {
    wtype -- "$1"
    wtype -k Return
}

tm_readback() {
    nvim_ex "call writefile([printf('%d', getpid()), expand('%:p'), printf('%d', &modified), getline(1)], '$1')"
}

tm_moved_lines() {
    grep -cF -- "${TM_PREFIX}moved $1" "$TM_LOG" || true
}

tm_move() {
    _tm_before=$(tm_moved_lines "$1")
    _tm_rc=0
    gdbus call --session --dest "$TM_APP_ID" --object-path "$TM_APP_PATH" \
        --method org.gtk.Actions.Activate "$TM_ACTION" "[<'$1'>]" "{}" >/dev/null || _tm_rc=$?
    if [ "$_tm_rc" -ne 0 ]; then
        echo "wolf-gnome tab-move smoke: gdbus Activate $TM_ACTION $1 exited $_tm_rc, not 0." >&2
        exit 248
    fi
    _tm_n=0
    while [ "$(tm_moved_lines "$1")" -le "$_tm_before" ]; do
        _tm_n=$((_tm_n + 1))
        if [ "$_tm_n" -ge "$FILE_TRIES" ]; then
            echo "wolf-gnome tab-move smoke: the action ran for $1 but the app logged no further" >&2
            echo "  moved line; its refused line, if any, is in this log." >&2
            exit 248
        fi
        sleep "$WAIT_INTERVAL"
    done
    sleep "$MOVE_SETTLE"
}

# GTK exports each application window as a child node of $TM_APP_PATH/window.
tm_windows() {
    _tw_n=0
    _tw_count=0
    _tw_out=
    while [ "$_tw_n" -lt "$FILE_TRIES" ]; do
        _tw_out=$(gdbus introspect --session --dest "$TM_APP_ID" \
            --object-path "$TM_APP_PATH/window" 2>&1) || true
        _tw_count=$(printf '%s\n' "$_tw_out" | grep -c '^  node [0-9][0-9]* {$' || true)
        if [ "$_tw_count" -eq "$1" ]; then
            return 0
        fi
        _tw_n=$((_tw_n + 1))
        sleep "$WAIT_INTERVAL"
    done
    echo "wolf-gnome tab-move smoke: wanted $1 application windows $2; the last" >&2
    echo "  introspection counted $_tw_count. A failed gdbus counts 0. It printed:" >&2
    printf '%s\n' "$_tw_out" >&2
    exit 240
}
"#;

/// The scenario, after [`TM_PRELUDE`], [`EXTRAS_HELPERS`], [`READBACK_HELPERS`] and
/// `recovery::with_nvim_pid_helper`'s helper.
///
/// 0. The launch, three Neovims, two windows, and `org.gtk.Actions.List` naming the action.
/// 1. In F0: readback R0; the `BufEnter` autocommand on [`TM_LANDING_FILE`]; the drawer, whose
///    shell writes its `WOLF_SESSION_ID` and pid; `<C-w>k`, the unsaved line, readback R1 and
///    the baseline capture.
/// 2. Move to a new window N: three windows, readback M1, three Neovims, the M2 captures, the drawer's shell
///    again (M3), then `:WolfNewTab`, readback M4a, `:WolfCloseTab` and readback M4b.
/// 3. Move to the next window, F: two windows, readback M5, three Neovims, `:w` and its readback.
/// 4. Move to the next window, K; `wolf` with F0's ID on the landing file, the landed file,
///    three Neovims.
/// 5. The quit and the freeze.
const TM_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome tab-move smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 255
fi

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 243 "wolf-gnome tab-move smoke"
wait_nvim_count 3 244 "at launch, with F's two tabs and K's one restored"
sleep "$RESTORE_SETTLE"
tm_windows 2 "at launch, F and K restored"

_tm_rc=0
gdbus call --session --dest "$TM_APP_ID" --object-path "$TM_APP_PATH" \
    --method org.gtk.Actions.List > "$TM_LIST" 2>&1 || _tm_rc=$?
if [ "$_tm_rc" -ne 0 ] || ! grep -qF -- "'$TM_ACTION'" "$TM_LIST"; then
    echo "wolf-gnome tab-move smoke: org.gtk.Actions.List exited $_tm_rc or lists no $TM_ACTION:" >&2
    cat "$TM_LIST" >&2
    exit 247
fi

# --- Leg 1: F0's Neovim, its drawer and an unsaved line ------------------------
nvim_ex "call writefile([printf('%d', getpid()), expand('%:p')], '$TM_READ_R0')"
wait_file "$TM_READ_R0" || exit 245
nvim_ex "autocmd BufEnter */$TM_LANDING_NAME call writefile(['landed'], '$TM_LANDED')"
wtype -M ctrl -k grave -m ctrl
sleep "$DRAWER_SETTLE"
tm_shell "printf '%s\n%s\n' \"\${WOLF_SESSION_ID-unset}\" \"\$\$\" > '$TM_SHELL_0'"
wait_file "$TM_SHELL_0" || exit 246
chord_w k
wtype -- "ggO$TM_WORD"
wtype -k Escape
sleep "$SETTLE"
tm_readback "$TM_READ_R1"
wait_file "$TM_READ_R1" || exit 245
sleep "$SETTLE"
grim "$TM_BASE_PNG"

# --- Leg 2: F0 into a new window ----------------------------------------------
tm_move "$TM_TO_NEW"
tm_windows 3 "once F0 moved into a new window"
tm_readback "$TM_READ_M1"
wait_file "$TM_READ_M1" || exit 249
wait_nvim_count 3 250 "after F0 moved into a new window"
_tm_i=1
while [ "$_tm_i" -le "$TM_SHOTS" ]; do
    sleep "$SETTLE"
    grim "${TM_SHOT_STEM}${_tm_i}.png"
    _tm_i=$((_tm_i + 1))
done
chord_w j
tm_shell "printf '%s\n%s\n' \"\${WOLF_SESSION_ID-unset}\" \"\$\$\" > '$TM_SHELL_M3'"
wait_file "$TM_SHELL_M3" || exit 246
chord_w k
nvim_ex "WolfNewTab"
sleep "$TABS_BAR_SETTLE"
wait_nvim_count 4 251 "after :WolfNewTab in the new window"
sleep "$SETTLE"
nvim_ex "call writefile([printf('%d', getpid()), expand('%:t')], '$TM_READ_M4A')"
wait_file "$TM_READ_M4A" || exit 249
nvim_ex "WolfCloseTab"
sleep "$TABS_BAR_SETTLE"
wait_nvim_count 3 251 "after :WolfCloseTab in the new window's second tab"
nvim_ex "call writefile([printf('%d', getpid())], '$TM_READ_M4B')"
wait_file "$TM_READ_M4B" || exit 249

# --- Leg 3: F0 back onto F's bar, which empties N -----------------------------
tm_move "$TM_TO_NEXT"
tm_windows 2 "once F0 moved back onto F's bar, which empties N"
tm_readback "$TM_READ_M5"
wait_file "$TM_READ_M5" || exit 249
wait_nvim_count 3 250 "after F0 moved back onto F's bar"
nvim_ex "w"
nvim_ex "call writefile([printf('%d', &modified)], '$TM_READ_W')"
expect_read "$TM_READ_W" "0" 249

# --- Leg 4: F0 onto K's bar, then wolf with its session ID --------------------
tm_move "$TM_TO_NEXT"
tm_id0=$(sed -n 1p "$TM_SHELL_0")
_tm_rc=0
WOLF_SESSION_ID="$tm_id0" "$WOLF_CMD" "$TM_LANDING" || _tm_rc=$?
if [ "$_tm_rc" -ne 0 ]; then
    echo "wolf-gnome tab-move smoke: WOLF_SESSION_ID=$tm_id0 wolf $TM_LANDING exited $_tm_rc, not 0." >&2
    exit 252
fi
wait_file "$TM_LANDED" || exit 253
wait_nvim_count 3 250 "after wolf with F0's session ID"

quit_app "wolf-gnome tab-move smoke"
if ! freeze_state "$TM_STATE_SRC" "$TM_STATE_COPY"; then
    echo "wolf-gnome tab-move smoke: the app left no wolf.sqlite in $TM_STATE_SRC." >&2
    exit 254
fi
exit 0
"#;

/// A readback [`TM_PRELUDE`]'s `tm_readback` wrote: the pid, buffer path, `&modified` and
/// first line of the Neovim keys reached.
#[derive(Debug, PartialEq)]
struct TmRead {
    pid: String,
    path: String,
    modified: String,
    line1: String,
}

fn tm_read(path: &Path) -> TmRead {
    let raw = read_readback(path, SMOKE);
    let mut lines = raw.lines().map(|line| line.trim().to_owned());
    let mut next = || lines.next().unwrap_or_default();
    TmRead {
        pid: next(),
        path: next(),
        modified: next(),
        line1: next(),
    }
}

/// The smoke's name, for every message.
const SMOKE: &str = "a_tab_moves_between_windows_with_its_neovim_under_cage";

/// The band of the preview pane's page M2 counts ink in, in output pixels: the right half of
/// F0's `Vertical[edit, preview]` split, inset as `preview_appearance.rs`'s bands are, between
/// the pane's statusbar strip and the open drawer's handle.
///
/// Its columns sit inside the preview whether or not the window shows the sidebar, since the
/// pane area then only widens leftward.
fn tm_preview_band() -> SampleRect {
    let (area_x, area_y, area_w, _) = preview_theme_pane_area();
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
    let strip_h = drawer_paned_at(output_h).statusbar_h;
    let handle_y = drawer_strip_edges().handle_y;
    let band = SampleRect {
        x0: pixel_index(
            area_x + area_w / 2.0 + BAND_X_INSET_PX,
            "the preview band's first column",
        ),
        x1: pixel_index(output_w - BAND_X_INSET_PX, "the preview band's last column"),
        y0: pixel_index(
            area_y + strip_h + TM_BAND_INSET_Y_PX,
            "the preview band's first row",
        ),
        y1: pixel_index(handle_y - TM_BAND_INSET_Y_PX, "the preview band's last row"),
    };
    assert!(
        band.x1 > band.x0 && band.y1 > band.y0,
        "{SMOKE}: the preview band {band:?} is empty, so its ink would read 0 before and after \
         the move and M2 would be vacuous. Re-derive it from CAGE_OUTPUT_*_EXPECTED, \
         OVERLAY_ORIGIN_*_EXPECTED and the drawer's default share."
    );
    band
}

/// How many pixels of `rect` in the capture at `png` are ink: farther than
/// [`TM_INK_DISTANCE`] from the band's dominant colour.
fn tm_ink(png: &Path, rect: SampleRect, label: &str) -> usize {
    let capture = decode_capture(png, SMOKE, label);
    let mut counts: std::collections::BTreeMap<Rgb8, usize> = std::collections::BTreeMap::new();
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            *counts.entry(capture.pixel(x, y)).or_default() += 1;
        }
    }
    let background = counts
        .iter()
        .max_by_key(|(_, count)| **count)
        .map(|(colour, _)| *colour)
        .unwrap_or_else(|| panic!("{SMOKE}: the preview band {rect:?} holds no pixel"));
    counts
        .iter()
        .filter(|(colour, _)| channel_distance(**colour, background) > TM_INK_DISTANCE)
        .map(|(_, count)| *count)
        .sum()
}

/// The two lines a drawer's shell wrote: its `WOLF_SESSION_ID`, then its pid.
fn tm_shell_read(path: &Path) -> (String, String) {
    let raw = read_readback(path, SMOKE);
    let mut lines = raw.lines().map(|line| line.trim().to_owned());
    (
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
    )
}

/// The directory of each tab of each window in `state`.
fn tm_window_dirs(state: &WindowState) -> Vec<Vec<String>> {
    state
        .windows
        .iter()
        .map(|w| w.tabs.iter().map(|t| t.directory.clone()).collect())
        .collect()
}

/// **A tab moved between windows keeps its Neovim, its buffers, its terminals, its preview and
/// its session ID, and the window it empties closes.**
///
/// Planted: window F, front, holds F0 on [`TM_F0_DIR`], selected, as `Vertical[edit doc,
/// preview doc]` focused on the edit pane, and F1 on [`TM_F1_DIR`]; window K holds K0 on
/// [`TM_K0_DIR`]. Each tab is on a file of its own directory.
///
/// In F0, the setup records its Neovim's pid P0, adds a `BufEnter` autocommand on
/// [`TM_LANDING_FILE`], opens the drawer, whose shell records its `WOLF_SESSION_ID` ID0 and pid
/// S0, types [`TM_WORD`] unsaved above line 1, and captures the preview's band. Leg 2 moves F0 into
/// a new window N, which cage maps on top. Leg 3 moves it onto the bar of F, the window after N
/// in the stacking order, which empties N. Leg 4 moves it onto K's bar, F then being front, and
/// runs `wolf` with ID0 on a file of K0's project.
///
/// Premises: keys reach the newest toplevel under cage, and the one below once it closes,
/// which `close_window.rs`'s Quit smoke measures; the action's `gdbus` call returns once it has
/// run, measured with GLib 2.88.3 under cage 0.3.1. The app starts in `HOME`, so the launch
/// plans only the planted windows. GTK exports each application window at
/// `<app path>/window/<n>` and drops a closed one's node, measured with GTK 4.22.4 under cage
/// 0.3.1. Unmeasured: WebKitGTK repaints a web view
/// reparented into another toplevel, which M2 measures.
///
/// ## Assertions
///
/// | ID | assertion |
/// | --- | --- |
/// | — | premise: two windows at launch; R0 and R1 come from F0's edit pane, R1 modified with [`TM_WORD`]; the baseline band holds [`TM_BASELINE_INK_MIN`] ink |
/// | I1 | ID0 parses to the session the planted state saves F0 under: a restored tab's terminals carry its saved session |
/// | M1 | three windows; in N: pid P0, the document, modified, line 1 [`TM_WORD`]; three Neovims |
/// | M2 | a capture in N holds [`TM_PREVIEW_INK_FRACTION`] of the baseline's band ink |
/// | M3 | in N the drawer's shell is S0 with ID0 |
/// | M4 | New Tab in N runs a Neovim other than P0 on `Untitled.md`; once it closes, keys reach P0 |
/// | M5 | two windows, so N closed; in F: pid P0, the document, modified, line 1 [`TM_WORD`]; three Neovims. The readback cannot show that N closed: after the transfer GTK leaves N's focus widget on F0's strip, so keys typed in an open N still reach F0 in F |
/// | M7 | `wolf` with ID0 on a file of K0's project fires F0's autocommand, in K; three Neovims |
/// | S1 | the save holds F as [`TM_F1_DIR`] alone, then K as [`TM_K0_DIR`], [`TM_F0_DIR`] |
/// | S2 | K's active tab is F0, index 1 |
/// | S3 | F0 saves a leaf on [`TM_LANDING_FILE`] beside its preview leaf; K0 holds no such leaf |
/// | I2 | the save holds F and K under their planted window IDs |
/// | I3 | the save holds F1, K0 and F0, F0 after its moves, under their planted tab IDs |
#[test]
fn a_tab_moves_between_windows_with_its_neovim_under_cage() {
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let home = smoke_home(&cwd);
    let f0_dir = make_dir(SMOKE, home, TM_F0_DIR);
    let f1_dir = make_dir(SMOKE, home, TM_F1_DIR);
    let k0_dir = make_dir(SMOKE, home, TM_K0_DIR);
    let write = |dir: &str, name: &str, body: &str| -> String {
        let path = Path::new(dir).join(name);
        std::fs::write(&path, format!("{body}\n"))
            .unwrap_or_else(|e| panic!("{SMOKE}: failed to write {}: {e}", path.display()));
        path.to_string_lossy().into_owned()
    };
    let doc = write(&f0_dir, TM_DOC_FILE, TM_DOC_BODY);
    let f1_file = write(&f1_dir, TM_F1_FILE, "# Beech");
    let k0_file = write(&k0_dir, TM_K0_FILE, "# Cedar");
    let landing = write(&k0_dir, TM_LANDING_FILE, "# Landing");
    assert!(
        !TM_DOC_BODY.contains(TM_WORD),
        "{SMOKE}: premise: the document must not hold {TM_WORD:?}, or a buffer reloaded from \
         disk could read it back"
    );

    let state = smoke_state_dir(&cwd);
    let socket = wolf_core::open_socket_path(&state);
    assert!(
        socket.is_ok(),
        "{SMOKE}: premise: the app's socket in {} must fit the socket path limit, or `wolf` \
         cannot reach the app and M7 is not about the tab's ID: {socket:?}. Point TMPDIR \
         somewhere shorter.",
        state.display()
    );

    let tab = |directory: &str, root: Node| Tab {
        id: wolf_core::TabId::random(),
        directory: directory.to_owned(),
        content: TabContent {
            root: Some(root),
            focused: Some(PaneRef::Pane(0)),
            ..TabContent::default()
        },
    };
    let f0_root = Node::Layout(Layout {
        orientation: PaneOrientation::Vertical,
        weights: vec![0.5, 0.5],
        children: vec![
            Node::Pane(Pane::Edit {
                path: doc.clone(),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: wolf_core::PreviewTheme::Traditional,
            }),
            Node::Pane(Pane::Preview {
                path: doc.clone(),
                scroll: None,
                theme: wolf_core::PreviewTheme::Traditional,
            }),
        ],
    });
    let simple = |path: &str| {
        Node::Pane(Pane::Edit {
            path: path.to_owned(),
            cursor: None,
            top_line: None,
            in_place: false,
            theme: wolf_core::PreviewTheme::Traditional,
        })
    };
    let planted = WindowState {
        windows: vec![
            planted_window(
                0,
                vec![tab(&f0_dir, f0_root), tab(&f1_dir, simple(&f1_file))],
            ),
            planted_window(0, vec![tab(&k0_dir, simple(&k0_file))]),
        ],
    };
    plant_window_state(SMOKE, &cwd, &planted);
    let f0_session = {
        let store = AppStateStore::open(&smoke_state_dir(&cwd));
        let _ = store.window_state();
        let f0 = planted.windows[0].tabs[0].id;
        store.tab_session(f0).unwrap_or_else(|| {
            panic!("{SMOKE}: premise: the planted state must save F0 {f0} under a session")
        })
    };

    let rt: &Path = &runtime_dir;
    let read_r0 = rt.join("tm_read_r0.txt");
    let read_r1 = rt.join("tm_read_r1.txt");
    let shell_0 = rt.join("tm_shell_0.txt");
    let base_png = rt.join("tm_base.png");
    let read_m1 = rt.join("tm_read_m1.txt");
    let shell_m3 = rt.join("tm_shell_m3.txt");
    let read_m4a = rt.join("tm_read_m4a.txt");
    let read_m4b = rt.join("tm_read_m4b.txt");
    let read_m5 = rt.join("tm_read_m5.txt");
    let read_w = rt.join("tm_read_w.txt");
    let landed = rt.join("tm_landed.txt");
    let list = rt.join("tm_actions.txt");
    let shot_stem = rt.join("tm_shot_");
    let shots: Vec<PathBuf> = (1..=TM_SHOTS)
        .map(|i| rt.join(format!("tm_shot_{i}.png")))
        .collect();
    for path in [
        &read_r0, &read_r1, &shell_0, &base_png, &read_m1, &shell_m3, &read_m4a, &read_m4b,
        &read_m5, &read_w, &landed, &list,
    ]
    .into_iter()
    .chain(&shots)
    {
        clear_evidence(path, SMOKE);
    }
    let frozen = frozen_state_dir(rt, "wolf_gnome_tab_move_state", SMOKE);
    let frozen_db = frozen.join(STATE_DB_NAME);

    let scenario = with_nvim_pid_helper(&format!(
        "{TM_PRELUDE}\n{EXTRAS_HELPERS}\n{READBACK_HELPERS}\n{TM_BODY}"
    ));
    let status = cage_command(&scenario, &cwd, &runtime_dir)
        // The app starts in HOME, which plans no project, so the restore opens no extra folder
        // window for the cwd.
        .current_dir(home)
        .env(SMOKE_TAB_MOVE_ENV, "1")
        .env("WOLF_BIN", env!("CARGO_BIN_EXE_wolf-gnome"))
        .env("WOLF_CMD", wolf_command_bin())
        .env("TM_APP_ID", TM_APP_ID)
        .env("TM_APP_PATH", TM_APP_PATH)
        .env("TM_ACTION", SMOKE_TAB_MOVE_ACTION)
        .env("TM_PREFIX", SMOKE_TAB_MOVE_PREFIX)
        .env("TM_TO_NEW", SMOKE_TAB_MOVE_TO_NEW)
        .env("TM_TO_NEXT", SMOKE_TAB_MOVE_TO_NEXT)
        .env("TM_LOG", rt.join(CAGE_LOG_NAME))
        .env("TM_LIST", &list)
        .env("TM_WORD", TM_WORD)
        .env("TM_LANDING", &landing)
        .env("TM_LANDING_NAME", TM_LANDING_FILE)
        .env("TM_LANDED", &landed)
        .env("TM_READ_R0", &read_r0)
        .env("TM_READ_R1", &read_r1)
        .env("TM_SHELL_0", &shell_0)
        .env("TM_BASE_PNG", &base_png)
        .env("TM_READ_M1", &read_m1)
        .env("TM_SHOTS", TM_SHOTS.to_string())
        .env("TM_SHOT_STEM", &shot_stem)
        .env("TM_SHELL_M3", &shell_m3)
        .env("TM_READ_M4A", &read_m4a)
        .env("TM_READ_M4B", &read_m4b)
        .env("TM_READ_M5", &read_m5)
        .env("TM_READ_W", &read_w)
        .env("TM_STATE_SRC", &state)
        .env("TM_STATE_COPY", &frozen)
        .status()
        .expect("failed to spawn `cage` for the tab-move scenario");

    let mut files = vec![
        &read_r0, &read_r1, &shell_0, &base_png, &read_m1, &shell_m3, &read_m4a, &read_m4b,
        &read_m5, &read_w, &landed, &frozen_db,
    ];
    files.extend(&shots);
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &files,
        codes: TM_CODES,
    };

    // --- Premises: keys reach F0's edit pane, and its preview draws ink -------------------
    evidence.require(&[&read_r0, &shell_0, &read_r1, &base_png], "setup");
    let r0 = read_readback(&read_r0, SMOKE);
    let mut r0_lines = r0.lines().map(str::trim);
    let p0 = r0_lines.next().unwrap_or_default().to_owned();
    assert_eq!(
        r0_lines.next(),
        Some(doc.as_str()),
        "{SMOKE}: premise: R0 must come from F0's edit pane on the document; it reads {r0:?}. \
         Another file means keys reach another window or tab at launch than the planted front \
         window's selected tab, and nothing below says which window a tab is in"
    );
    let r1 = tm_read(&read_r1);
    assert_eq!(
        r1,
        TmRead {
            pid: p0.clone(),
            path: doc.clone(),
            modified: "1".to_owned(),
            line1: TM_WORD.to_owned(),
        },
        "{SMOKE}: premise: after the drawer and <C-w>k, R1 must come from F0's edit pane, \
         modified, with {TM_WORD:?} on line 1. Another path means <C-w>k left the drawer for \
         the preview; an unmodified buffer means the typed line went to the drawer's shell"
    );
    let (id0, s0) = tm_shell_read(&shell_0);
    assert_eq!(
        wolf_core::SessionId::parse(&id0),
        Some(f0_session),
        "{SMOKE}: I1: F0's drawer shell read WOLF_SESSION_ID as {id0:?}; want the session \
         {f0_session} the planted state saves F0 under. Another ID means the restored tab's core \
         was given a session of its own; None, as for `unset`, means the tab's terminals carry \
         none, so M3 and M7 could not compare one"
    );
    let band = tm_preview_band();
    let baseline = tm_ink(&base_png, band, "the baseline");
    assert!(
        baseline >= TM_BASELINE_INK_MIN,
        "{SMOKE}: premise: F0's preview band {band:?} holds {baseline} ink pixels before any \
         move, under the {TM_BASELINE_INK_MIN} M2 needs to mean anything. The preview did not \
         render, or the band misses it: re-derive the band before reading M2"
    );

    // --- M1: the moved tab keeps its Neovim and its unsaved buffer ------------------------
    evidence.require(&[&read_m1], "M1");
    let m1 = tm_read(&read_m1);
    assert_eq!(
        m1,
        TmRead {
            pid: p0.clone(),
            path: doc.clone(),
            modified: "1".to_owned(),
            line1: TM_WORD.to_owned(),
        },
        "{SMOKE}: M1: in the new window, keys must reach F0's own Neovim P0 on the document, \
         still modified with {TM_WORD:?} on line 1. Another pid means the new window opened a \
         tab of its own, or F0 was restarted; an unmodified buffer means its edits were lost"
    );

    // --- M2: the moved preview repaints in its new window --------------------------------
    evidence.require(&shots.iter().collect::<Vec<_>>(), "M2");
    let moved: Vec<usize> = shots
        .iter()
        .enumerate()
        .map(|(i, png)| tm_ink(png, band, &format!("M2's capture {}", i + 1)))
        .collect();
    eprintln!("{SMOKE} readings: preview band {band:?}: baseline ink {baseline}, moved {moved:?}");
    let floor = baseline as f64 * TM_PREVIEW_INK_FRACTION;
    assert!(
        moved.iter().any(|&ink| ink as f64 >= floor),
        "{SMOKE}: M2: no capture of the new window shows the preview band with at least \
         {TM_PREVIEW_INK_FRACTION} of the baseline's {baseline} ink pixels; they read {moved:?}. \
         Near zero means the moved pane view does not draw in its new window, or its web view \
         stays blank after the reparent"
    );

    // --- M3: the drawer's shell came along ------------------------------------------------
    evidence.require(&[&shell_m3], "M3");
    assert_eq!(
        tm_shell_read(&shell_m3),
        (id0.clone(), s0.clone()),
        "{SMOKE}: M3: in the new window the drawer's shell must be F0's, (WOLF_SESSION_ID, pid) = \
         ({id0}, {s0}). Another pid means the terminal was restarted; another ID means the tab \
         was given a new identity"
    );

    // --- M4: the new window opens and closes its own tabs --------------------------------
    evidence.require(&[&read_m4a, &read_m4b], "M4");
    let m4a = read_readback(&read_m4a, SMOKE);
    let mut m4a_lines = m4a.lines().map(str::trim);
    let (t_pid, t_name) = (m4a_lines.next(), m4a_lines.next());
    assert!(
        t_pid.is_some_and(|pid| pid != p0)
            && t_name == Some(wolf_gnome::save_ui::UNTITLED_SAVE_NAME),
        "{SMOKE}: M4: :WolfNewTab in the new window must select a fresh tab on {}, whose Neovim \
         is not P0 ({p0}); it reads {m4a:?}. P0 means the new tab never got the keys, so the \
         window's shell does not drive the tabs it holds",
        wolf_gnome::save_ui::UNTITLED_SAVE_NAME
    );
    assert_eq!(
        read_trimmed(&read_m4b, SMOKE),
        p0,
        "{SMOKE}: M4: once the new tab closes, keys in the new window must reach F0's Neovim \
         P0 again"
    );

    // --- M5: back on F's bar, N gone -----------------------------------------------------
    evidence.require(&[&read_m5, &read_w], "M5");
    let m5 = tm_read(&read_m5);
    assert_eq!(
        m5,
        TmRead {
            pid: p0.clone(),
            path: doc.clone(),
            modified: "1".to_owned(),
            line1: TM_WORD.to_owned(),
        },
        "{SMOKE}: M5: once F0 moved back onto F's bar, the front window must be F with F0 \
         selected: P0 on the document, modified, {TM_WORD:?} on line 1. Exit 240 is the count \
         that sees the emptied window stay open; exit 249 means keys reached no Neovim in F"
    );

    // --- M7: wolf with F0's ID reaches F0 in K -------------------------------------------
    evidence.require(&[&landed], "M7");
    assert_eq!(
        read_trimmed(&landed, SMOKE),
        "landed",
        "{SMOKE}: M7: F0's autocommand wrote something other than its marker"
    );

    // --- S1 to S3: the saved state --------------------------------------------------------
    evidence.require(&[&frozen_db], "S1");
    let saved = frozen_window_state(&frozen, SMOKE, "the save at the quit");
    assert_eq!(
        tm_window_dirs(&saved),
        vec![vec![f1_dir.clone()], vec![k0_dir.clone(), f0_dir.clone()]],
        "{SMOKE}: S1: the save must hold F with F1 alone, then K with K0 and F0 at the end of \
         its bar. F0 still in F means the registries did not follow the last move; a third \
         window means the emptied window was saved or not closed"
    );
    let k = &saved.windows[1];
    assert_eq!(
        k.active_tab, 1,
        "{SMOKE}: S2: K's active tab must be F0, where it landed; {} means the selection did \
         not follow the arrival",
        k.active_tab
    );
    let panes = |tab: &Tab| -> Vec<Pane> {
        tab.content
            .root
            .as_ref()
            .map(|root| root.panes().into_iter().cloned().collect())
            .unwrap_or_default()
    };
    let f0_panes = panes(&k.tabs[1]);
    let k0_panes = panes(&k.tabs[0]);
    assert!(
        f0_panes
            .iter()
            .any(|pane| matches!(pane, Pane::Edit { path, .. } if *path == landing))
            && f0_panes
                .iter()
                .any(|pane| matches!(pane, Pane::Preview { .. })),
        "{SMOKE}: S3: F0 must save an edit leaf on {landing} beside its preview leaf; it saves \
         {f0_panes:?}. No landing leaf means the request did not reach F0; no preview means its \
         panes were rebuilt"
    );
    assert!(
        !k0_panes
            .iter()
            .any(|pane| matches!(pane, Pane::Edit { path, .. } if *path == landing)),
        "{SMOKE}: S3: K0 must hold no leaf on {landing}; it saves {k0_panes:?}. One means the \
         request went to the file's project, not to the tab its ID names"
    );

    // --- I2 and I3: the saved IDs ---------------------------------------------------------
    let saved_window_ids: Vec<wolf_core::WindowId> = saved.windows.iter().map(|w| w.id).collect();
    let (planted_f, planted_k) = (planted.windows[0].id, planted.windows[1].id);
    assert_eq!(
        saved_window_ids,
        vec![planted_f, planted_k],
        "{SMOKE}: I2: the save must hold F under its planted ID {planted_f} and K under \
         {planted_k}; it holds {saved_window_ids:?}. Fresh IDs mean a restored window does not \
         keep the ID it was saved with"
    );
    let saved_tab_ids: Vec<Vec<wolf_core::TabId>> = saved
        .windows
        .iter()
        .map(|w| w.tabs.iter().map(|t| t.id).collect())
        .collect();
    let planted_tab = |w: usize, t: usize| planted.windows[w].tabs[t].id;
    let want = vec![
        vec![planted_tab(0, 1)],
        vec![planted_tab(1, 0), planted_tab(0, 0)],
    ];
    assert_eq!(
        saved_tab_ids, want,
        "{SMOKE}: I3: the save must hold F1 in F, then K0 and F0 in K, each under its planted \
         tab ID, as [[F1], [K0, F0]]. A fresh ID on F0 alone means a moved tab is saved under \
         an ID other than its own"
    );
    assert!(
        status.success(),
        "{SMOKE}: the scenario exited {status} after all of its evidence. {TM_CODES}"
    );
}

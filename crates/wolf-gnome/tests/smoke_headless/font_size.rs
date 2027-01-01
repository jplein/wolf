//! The font size smokes: Increase Font Size, Decrease Font Size and Reset Font Size change the
//! selected tab's font size at once, from their chords, the palette, their Ex commands and the
//! primary menu, and what is sized in the tab's cell follows. They read the window's grid and
//! Neovim's outer grid, a terminal pane's program, a second tab and a split, a Manuscript page
//! and where a press lands, each against the cell `cell_metrics_at` measures at the size.
//!
//! Every scenario follows [`POINTER_PREAMBLE`] and [`FC_HELPERS`], with the pointer helper's
//! files and every readback under the cage's runtime directory, never in the cwd the sidebar
//! lists. They declare no exit band and take the preamble's codes, `14` for a readback Neovim or
//! a shell never wrote, which the cage log names by its file, and `16` for a page script that
//! did not run, as `edit_in_place_view.rs`'s `page_script` exits.
//!
//! `cage` sizes the window to its output, so a step cannot change the window's size here, and
//! every expectation takes the pane area the geometry log measures. Each smoke prints its
//! expectations and readbacks on an `FCn readings:` line before it asserts.

use std::ffi::OsString;

use serde_json::Value;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::editor_inset::{self, EDITOR_PADDING_PX};
use wolf_gnome::window::{GEOMETRY_LOG_ENV, GEOMETRY_LOG_PREFIX};

use super::close_window::plant_two_file_tabs;
use super::edit_in_place_view::{SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{tab_bar_y, two_tab_x, EXTRAS_HELPERS};
use super::open_folder::canonical;
use super::pane_mode_toggles::PM_GROUP_TOP_PX;
use super::pointer::assert_fixture_fits;
use super::sidebar_toggles::TG_BAR_SPACING_PX;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::terminal::{paned_px, pin_terminal_smoke_shell, DRAWER_BAND_STRIP_EXTRA_PX};
use super::*;

/// One font size step in points: `font_size_ui::STEP`, re-typed.
pub(crate) const FC_STEP_PT: f64 = 1.0;

/// The smallest size a step reaches, in points: `font_size_ui::MIN_POINT_SIZE`, re-typed.
const FC_MIN_PT: f64 = 6.0;

/// [`FC_MIN_PT`] as the `WOLF_FONT_PT` string FC8 launches at.
const FC_MIN_PT_ENV: &str = "6";

/// The palette query for Increase Font Size, a subsequence of its title alone, which
/// [`assert_palette_queries_are_unique`] checks before launch.
const FC_INC_QUERY: &str = "incfont";

/// The palette query for Decrease Font Size, as [`FC_INC_QUERY`].
const FC_DEC_QUERY: &str = "decfont";

/// The palette query for Reset Font Size, as [`FC_INC_QUERY`].
const FC_RESET_QUERY: &str = "resetfont";

/// The three queries with the registry ids each must select alone.
const FC_QUERIES: [(&str, &str); 3] = [
    (FC_INC_QUERY, "increase_font_size"),
    (FC_DEC_QUERY, "decrease_font_size"),
    (FC_RESET_QUERY, "reset_font_size"),
];

/// The width of the header bar's primary menu button, an image button's.
const FC_MENU_BUTTON_W_PX: f64 = 34.0;

/// How far left of the output's right edge the menu button ends: the bar's 7 px end padding,
/// `cage`'s 108 px of window controls and a [`TG_BAR_SPACING_PX`], less the 1 px the bar's box
/// overhangs, the terms `pane_mode_toggles.rs` measures the group's inset from.
const FC_MENU_BUTTON_RIGHT_INSET_PX: f64 = 7.0 + 108.0 + TG_BAR_SPACING_PX - 1.0;

/// The height of the menu button, the pane mode group's, whose top [`PM_GROUP_TOP_PX`] is.
const FC_MENU_BUTTON_H_PX: f64 = 34.0;

/// What FC4 reads off the open primary menu as its premise: an item of the section the font
/// size items follow, which is on the menu whatever the font size items do.
pub(crate) const FC4_OCR_OPEN: &str = "toggle sidebar";

/// The primary menu's last item, which FC4 reads as its premise that End scrolled the popover
/// to its end, below every item it asserts.
pub(crate) const FC4_OCR_LAST: &str = "quit wolf";

/// The Reset Font Size item, as FC4 reads it.
pub(crate) const FC4_OCR_RESET: &str = "reset font size";

/// The Increase Font Size item, as FC4 reads it.
pub(crate) const FC4_OCR_INCREASE: &str = "increase font size";

/// The Decrease Font Size item, as FC4 reads it.
pub(crate) const FC4_OCR_DECREASE: &str = "decrease font size";

/// FC6's Markdown file. Nothing is OCRed off its page, so its name and text carry no term.
const FC6_DOC_FILE: &str = "fcdoc.md";

/// FC6's document: a paragraph whose body text the page script reads the style of.
const FC6_DOC_BODY: &str = "# Font size\n\nA paragraph to show.\n";

/// How many page scripts FC6 runs after its step before it settles for what it read, each
/// after the page script's own settle.
pub(crate) const FC6_PAGE_POLLS: &str = "6";

/// How far FC6's readings of the page's font size and line height may lie from the cell's
/// `size_px` and `cell_h`, in CSS px: the engine's rounding of a computed length.
pub(crate) const FC6_STYLE_TOLERANCE_PX: f64 = 0.01;

/// The script FC6 runs in the page: the computed font size and line height of its body, the
/// text Manuscript sets at the editor's cells.
const FC6_SCRIPT: &str = r#"(function () {
    const style = getComputedStyle(document.body);
    return JSON.stringify({ label: "FC6", font: style.fontSize, line: style.lineHeight });
})()"#;

/// The line and column FC7 presses at, at the stepped size. Column 20 is far enough into the
/// line that the launch cell maps its pixel to another column, as FC7 asserts first.
const FC7_TARGET: (i64, i64) = (8, 20);

/// The shell helpers every scenario here uses, after [`POINTER_PREAMBLE`] and
/// [`EXTRAS_HELPERS`].
///
/// `fc_chord <key>` presses Ctrl and the keysym `<key>`, `equal`, `minus` or `0`;
/// `fc_palette <query>` runs the palette's row for the query; `fc_ex <command>` types an Ex
/// command. Each then waits `FC_STEP_SETTLE`, which covers the tab's relayout, the grids'
/// resize and Neovim's answer. `fc_grid_read <file>` types Escape, which ends an operator a
/// chord read as a key left pending and does nothing in Normal mode, then has Neovim write
/// `winwidth(0) winheight(0) &columns &lines` into the file, and exits 14 when it never does.
pub(crate) const FC_HELPERS: &str = r#"
FC_STEP_SETTLE=2.0

fc_chord() {
    wtype -M ctrl -k "$1" -m ctrl
    sleep "$FC_STEP_SETTLE"
}

fc_palette() {
    wtype -M ctrl -M shift -k p -m shift -m ctrl
    sleep "$SETTLE"
    wtype -- "$1"
    sleep "$SETTLE"
    wtype -k Return
    sleep "$FC_STEP_SETTLE"
}

fc_ex() {
    wtype -- ":$1"
    wtype -k Return
    sleep "$FC_STEP_SETTLE"
}

fc_grid_read() {
    wtype -k Escape
    wtype -- ":call writefile([printf('%d %d %d %d', winwidth(0), winheight(0), &columns, &lines)], '$1')"
    wtype -k Return
    wait_file "$1" || exit 14
}
"#;

/// What this module's exit codes mean, for failure messages; the preamble's message follows.
const FC_CODES: &str = "Exit 14: Neovim, or the terminal pane's shell, never wrote a readback, \
     which the cage log names by its file. Exit 16: a page script did not run: gdbus is not on \
     PATH, its Activate of the page-script action exited non-zero, or the app logged no further \
     answer line.";

/// The grid a lone pane of the selected tab is given at `pt` points, as
/// `[winwidth(0), winheight(0), &columns, &lines]` reads it: the pane's grid, then Neovim's
/// outer grid, derived exactly.
///
/// The pane area is the overlay's, [`CAGE_OUTPUT_W_EXPECTED`] less [`OVERLAY_ORIGIN_X_EXPECTED`]
/// wide and [`CAGE_OUTPUT_H_EXPECTED`] less [`OVERLAY_ORIGIN_Y_EXPECTED`] and `tab_bar` high,
/// and a pane is that less the command line's strip, `cell_h` and
/// [`DRAWER_BAND_STRIP_EXTRA_PX`]. The pane's grid is `editor_inset::grid_size_for_pane` of it
/// at `smoke_strip_layout`'s strip and the column cap, and the outer grid
/// `geometry::grid_size_for` of the whole pane area, the command line's strip included, as
/// `PaneInner::resize_global` sizes grid 1, all at `cell_metrics_at(pt)`.
///
/// Of the sizes these smokes read a grid at, only the pane's rows at 6 points lie within a pixel
/// of a row's boundary, where the derivation reads one row fewer than the app.
fn fc_grid(pt: f64, tab_bar: f64) -> [i64; 4] {
    let cell = cell_metrics_at(pt);
    let strip = smoke_strip_layout(&cell);
    let area_w =
        exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED") - OVERLAY_ORIGIN_X_EXPECTED;
    let area_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED")
        - OVERLAY_ORIGIN_Y_EXPECTED
        - tab_bar;
    let pane_h = area_h - (cell.cell_h + DRAWER_BAND_STRIP_EXTRA_PX);
    let (cols, rows) = editor_inset::grid_size_for_pane(
        paned_px(area_w, "the pane area's width"),
        paned_px(pane_h, "a lone pane's height"),
        strip.height,
        EDITOR_PADDING_PX,
        cell.cell_h,
        editor_inset::column_cap(false, cell.cell_w),
    );
    let (outer_cols, outer_rows) = wolf_gnome::geometry::grid_size_for(
        paned_px(area_w, "the pane area's width"),
        paned_px(area_h, "the pane area's height"),
        cell.cell_w,
        cell.cell_h,
    );
    [cols, rows, outer_cols, outer_rows].map(i64::from)
}

/// The output pixel of the text grid's corner of a lone pane at `pt` points, with no tab bar:
/// `editor_inset::grid_rect` of the pane [`fc_grid`] derives, from the pane area's corner.
fn fc_grid_origin(pt: f64) -> (f64, f64) {
    let cell = cell_metrics_at(pt);
    let strip = smoke_strip_layout(&cell);
    let area_w =
        exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED") - OVERLAY_ORIGIN_X_EXPECTED;
    let pane_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED")
        - OVERLAY_ORIGIN_Y_EXPECTED
        - (cell.cell_h + DRAWER_BAND_STRIP_EXTRA_PX);
    let rect = editor_inset::grid_rect(
        area_w,
        pane_h,
        strip.height,
        EDITOR_PADDING_PX,
        editor_inset::column_cap(false, cell.cell_w),
    );
    (
        OVERLAY_ORIGIN_X_EXPECTED + rect.x,
        OVERLAY_ORIGIN_Y_EXPECTED + rect.y,
    )
}

/// The 1-based `(line, column)` of the cell under output pixel `(x, y)` of a grid whose corner
/// is `origin`, in cells `cell_w` by `cell_h`.
fn fc_cell_under(point: (i64, i64), origin: (f64, f64), cell: (f64, f64)) -> (i64, i64) {
    let along = |p: i64, o: f64, size: f64, what: &str| {
        let cells = ((exact_f64(p, what) - o) / size).floor();
        assert!(
            (0.0..1000.0).contains(&cells),
            "{what} {p} lies {cells} cells from the grid's corner {o}, which is no cell of a grid"
        );
        // Exact: `cells` is integral and range-checked above.
        cells as i64 + 1
    };
    (
        along(point.1, origin.1, cell.1, "a press's y"),
        along(point.0, origin.0, cell.0, "a press's x"),
    )
}

/// The files of one smoke under the cage's runtime directory, named `wolf_gnome_<tag>_<name>`.
pub(crate) struct FcFiles<'a> {
    /// The runtime directory.
    pub(crate) dir: &'a Path,
    /// The smoke's tag, as `fc1`.
    pub(crate) tag: &'a str,
}

impl FcFiles<'_> {
    /// The path of the file `name`, cleared of any earlier run's copy.
    pub(crate) fn fresh(&self, name: &str, smoke: &str) -> PathBuf {
        let path = self.dir.join(format!("wolf_gnome_{}_{name}", self.tag));
        clear_evidence(&path, smoke);
        path
    }
}

/// The `cage` command for a scenario of `body` after [`EXTRAS_HELPERS`] and [`FC_HELPERS`],
/// with the pointer helper's files under `runtime`'s directory and `out_png` the capture.
pub(crate) fn fc_command(
    body: &str,
    cwd: &Path,
    runtime: &CageRuntime<'_>,
    out_png: &Path,
) -> Command {
    let rt: &Path = runtime;
    let script = format!("{EXTRAS_HELPERS}\n{FC_HELPERS}\n{body}");
    let mut cmd = pointer_command(&script, cwd, runtime, out_png);
    cmd.env("CMD_FIFO", rt.join(POINTER_CMD_FIFO_NAME))
        .env("ACK_FILE", rt.join(POINTER_ACK_NAME))
        .env("HELPER_ERR", pointer_err_path(rt))
        .env("READY_FILE", pointer_ready_path(rt));
    cmd
}

/// Runs `cmd` and asserts the scenario ran to its end, naming this module's codes first.
pub(crate) fn fc_run(smoke: &str, mut cmd: Command, rt: &Path, out_png: &Path) {
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("{smoke}: failed to spawn `cage` for the scenario: {e}"));
    assert!(
        status.success(),
        "{smoke}: the scenario exited unsuccessfully ({status}). {FC_CODES} The pointer \
         preamble's own codes follow."
    );
    assert_pointer_scenario_succeeded(smoke, status, rt, out_png);
}

/// Reads a grid readback of [`FC_HELPERS`]' `fc_grid_read` as its four integers.
fn fc_read_grid(path: &Path, smoke: &str) -> [i64; 4] {
    let ints = read_ints(path, 4, smoke);
    [ints[0], ints[1], ints[2], ints[3]]
}

/// Asserts the readback `got`, taken at `when`, is `want`, the grid [`fc_grid`] derives at
/// `want_pt` points.
fn assert_grid(smoke: &str, when: &str, got: [i64; 4], want: [i64; 4], want_pt: f64) {
    assert_eq!(
        got, want,
        "{smoke}: {when}, Neovim reads [winwidth, winheight, &columns, &lines] = {got:?}, and the \
         grid of the cell at {want_pt} points is {want:?}. The readings line gives the grid at \
         each size this smoke steps through, so a reading equal to another size's is the step \
         that size answers"
    );
}

/// The last `wolf-geometry:` line's `overlay=` bounds between the cage log's `after` and
/// `before` lines, and every other one there, each as `[x, y, w, h]`.
fn fc_overlay_bounds(smoke: &str, rt: &Path, after: &str, before: &str) -> Vec<[f64; 4]> {
    let path = rt.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{smoke}: could not read the cage log {}: {e}",
            path.display()
        )
    });
    let lines: Vec<&str> = log.lines().collect();
    let start = lines
        .iter()
        .position(|line| *line == after)
        .unwrap_or_else(|| panic!("{smoke}: precondition: the cage log holds no {after:?} line"));
    let end = lines
        .iter()
        .position(|line| *line == before)
        .unwrap_or_else(|| panic!("{smoke}: precondition: the cage log holds no {before:?} line"));
    let last_before = lines[..start]
        .iter()
        .rev()
        .find(|line| line.starts_with(GEOMETRY_LOG_PREFIX))
        .unwrap_or_else(|| {
            panic!(
                "{smoke}: precondition: the cage log holds no {GEOMETRY_LOG_PREFIX} line before \
                 {after:?}, so {GEOMETRY_LOG_ENV} did not reach the app"
            )
        });
    std::iter::once(*last_before)
        .chain(
            lines[start..end]
                .iter()
                .copied()
                .filter(|line| line.starts_with(GEOMETRY_LOG_PREFIX)),
        )
        .map(|line| {
            let field = line
                .split_whitespace()
                .find_map(|field| field.strip_prefix("overlay="))
                .unwrap_or_else(|| panic!("{smoke}: the geometry line {line:?} has no overlay="));
            let values: Vec<f64> = field
                .split(',')
                .map(|v| {
                    v.parse()
                        .unwrap_or_else(|e| panic!("{smoke}: {line:?}'s overlay= {field}: {e}"))
                })
                .collect();
            <[f64; 4]>::try_from(values).unwrap_or_else(|v| {
                panic!(
                    "{smoke}: {line:?}'s overlay= holds {} values, not 4",
                    v.len()
                )
            })
        })
        .collect()
}

// --- FC1: the chords in an editor pane -------------------------------------------------------

/// The line FC1 writes once its launch readback has landed; the geometry lines after it are the
/// steps'.
const FC1_STEPS_MARKER: &str = "FC1_STEPS";

/// The line FC1 writes after its last readback; the geometry lines after it are teardown.
const FC1_END_MARKER: &str = "FC1_END";

/// Body of [`font_size_chords_regrid_an_editor_pane_under_cage`]: R0 at launch, then `Ctrl+=`
/// and R1, `Ctrl+-` and R2, `Ctrl+=` twice and R3, `Ctrl+0` and R4.
const FC1_BODY: &str = r#"
fc_grid_read "$FC_R0"
echo "$FC_STEPS_MARKER" >&2
fc_chord equal
fc_grid_read "$FC_R1"
fc_chord minus
fc_grid_read "$FC_R2"
fc_chord equal
fc_chord equal
fc_grid_read "$FC_R3"
fc_chord 0
fc_grid_read "$FC_R4"
echo "$FC_END_MARKER" >&2
hsend quit
exit 0
"#;

/// **FC1. `Ctrl+=`, `Ctrl+-` and `Ctrl+0` step an editor pane's font size and give Neovim the
/// grid of the cell at the new size, with the window's size unchanged.**
///
/// One edit pane at the launch size, with the geometry log on. Each readback is
/// `[winwidth(0), winheight(0), &columns, &lines]`, the pane's grid and the outer grid.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | R0 is the grid at the launch size, its outer grid the whole pane area's | discriminator of the launch outer grid, and premise: the derivation holds |
/// | 2 | the grid one step up has fewer columns and fewer rows | premise: a step shows |
/// | 3 | R1, after `Ctrl+=`, is the grid one step up | discriminator |
/// | 4 | R2, after `Ctrl+-`, is R0 | discriminator |
/// | 5 | R3, after `Ctrl+=` twice, is the grid two steps up | discriminator |
/// | 6 | R4, after `Ctrl+0`, is R0 | discriminator |
/// | 7 | the overlay stands at the launch's bounds through the steps | precondition |
///
/// Assertion 7 holds under `cage` whatever a step does, since `cage` sizes the window to its
/// output; it is the precondition of every expectation's pane area, not the window's behaviour.
#[test]
fn font_size_chords_regrid_an_editor_pane_under_cage() {
    const SMOKE: &str = "font_size_chords_regrid_an_editor_pane_under_cage";

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    let files = FcFiles {
        dir: rt,
        tag: "fc1",
    };
    let reads: Vec<PathBuf> = (0..5)
        .map(|k| files.fresh(&format!("r{k}.txt"), SMOKE))
        .collect();
    let out_png = rt.join("wolf_gnome_fc1_unused.png");

    let mut cmd = fc_command(FC1_BODY, &cwd, &runtime_dir, &out_png);
    for (k, path) in reads.iter().enumerate() {
        cmd.env(format!("FC_R{k}"), path);
    }
    cmd.env(GEOMETRY_LOG_ENV, "1")
        .env("FC_STEPS_MARKER", FC1_STEPS_MARKER)
        .env("FC_END_MARKER", FC1_END_MARKER);
    fc_run(SMOKE, cmd, rt, &out_png);

    let launch = smoke_font_pt();
    let want = [launch, launch + FC_STEP_PT, launch + 2.0 * FC_STEP_PT].map(|pt| fc_grid(pt, 0.0));
    let got: Vec<[i64; 4]> = reads.iter().map(|path| fc_read_grid(path, SMOKE)).collect();
    let overlays = fc_overlay_bounds(SMOKE, rt, FC1_STEPS_MARKER, FC1_END_MARKER);
    eprintln!(
        "FC1 readings: grids at {launch}, {} and {} pt {want:?}; R0 to R4 {got:?}; overlay \
         bounds {overlays:?}",
        launch + FC_STEP_PT,
        launch + 2.0 * FC_STEP_PT
    );

    assert_grid(SMOKE, "at launch", got[0], want[0], launch);
    assert!(
        want[1][0] < want[0][0] && want[1][1] < want[0][1],
        "{SMOKE}: premise: the grid one step up, {:?}, must have fewer columns and fewer rows \
         than the launch size's, {:?}, or a step that changed nothing could pass for one",
        want[1],
        want[0]
    );
    assert_grid(SMOKE, "after Ctrl+=", got[1], want[1], launch + FC_STEP_PT);
    assert_grid(SMOKE, "after Ctrl+= and Ctrl+-", got[2], want[0], launch);
    assert_grid(
        SMOKE,
        "after Ctrl+-, then Ctrl+= twice",
        got[3],
        want[2],
        launch + 2.0 * FC_STEP_PT,
    );
    assert_grid(
        SMOKE,
        "after two steps up and Ctrl+0",
        got[4],
        want[0],
        launch,
    );

    let area = [
        OVERLAY_ORIGIN_X_EXPECTED,
        OVERLAY_ORIGIN_Y_EXPECTED,
        exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED") - OVERLAY_ORIGIN_X_EXPECTED,
        exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED") - OVERLAY_ORIGIN_Y_EXPECTED,
    ];
    assert!(
        overlays.iter().all(|bounds| *bounds == area),
        "{SMOKE}: precondition: the overlay's bounds through the steps are {overlays:?}, the \
         first the launch's settled bounds, and every expectation takes the pane area {area:?}"
    );
}

// --- FC2: a terminal pane's program ----------------------------------------------------------

/// Body of [`a_font_size_step_resizes_a_terminal_panes_program_under_cage`]: S0, the shell's
/// `stty size` at launch, then `Ctrl+=` with no Escape, which would reach the shell, and S1.
const FC2_BODY: &str = r#"
fc_shell_size() {
    wtype -- "stty size > '$1'"
    wtype -k Return
    wait_file "$1" || exit 14
}

fc_shell_size "$FC_S0"
fc_chord equal
fc_shell_size "$FC_S1"
hsend quit
exit 0
"#;

/// **FC2. A step in a terminal pane tells its program the size of the cell at the new size.**
///
/// The launch pane is the `WOLF_SMOKE_TERMINAL` hook's `/bin/sh`, whose `stty size` is the
/// pane's rows and columns. A chord that reached the shell would have typed its sequence into
/// the shell's line before S1's command.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | S0 is the rows and columns of the grid at the launch size | premise |
/// | 2 | S1 is the rows and columns of the grid one step up | discriminator |
#[test]
fn a_font_size_step_resizes_a_terminal_panes_program_under_cage() {
    const SMOKE: &str = "a_font_size_step_resizes_a_terminal_panes_program_under_cage";

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    let files = FcFiles {
        dir: rt,
        tag: "fc2",
    };
    let s0 = files.fresh("s0.txt", SMOKE);
    let s1 = files.fresh("s1.txt", SMOKE);
    let out_png = rt.join("wolf_gnome_fc2_unused.png");

    let mut cmd = fc_command(FC2_BODY, &cwd, &runtime_dir, &out_png);
    pin_terminal_smoke_shell(&mut cmd)
        .env("WOLF_SMOKE_TERMINAL", "/bin/sh")
        .env("FC_S0", &s0)
        .env("FC_S1", &s1);
    fc_run(SMOKE, cmd, rt, &out_png);

    let launch = smoke_font_pt();
    let want = [launch, launch + FC_STEP_PT].map(|pt| {
        let grid = fc_grid(pt, 0.0);
        [grid[1], grid[0]]
    });
    let got = [&s0, &s1].map(|path| {
        let ints = read_ints(path, 2, SMOKE);
        [ints[0], ints[1]]
    });
    eprintln!(
        "FC2 readings: rows and columns at {launch} and {} pt {want:?}; S0 and S1 {got:?}",
        launch + FC_STEP_PT
    );

    assert_eq!(
        got[0], want[0],
        "{SMOKE}: premise: at launch the shell's stty size is {:?}, and the grid at {launch} \
         points has rows and columns {:?}",
        got[0], want[0]
    );
    assert_eq!(
        got[1],
        want[1],
        "{SMOKE}: after Ctrl+= the shell's stty size is {:?}, the grid at {} points has rows and \
         columns {:?}, and at {launch} points {:?}",
        got[1],
        launch + FC_STEP_PT,
        want[1],
        want[0]
    );
}

// --- FC3: the palette and the Ex commands ----------------------------------------------------

/// The readbacks [`FC3_BODY`] writes after its launch one, in order, with the steps' net size
/// in steps from the launch size.
const FC3_STEPS: [(&str, f64); 8] = [
    ("P1", 1.0),
    ("P2", 0.0),
    ("P3", 2.0),
    ("P4", 0.0),
    ("E1", 1.0),
    ("E2", 0.0),
    ("E3", 2.0),
    ("E4", 0.0),
];

/// Body of [`the_font_size_commands_run_from_the_palette_and_neovim_under_cage`]: R0, then from
/// the palette Increase and P1, Decrease and P2, Increase twice and P3, Reset and P4, then the
/// same from Neovim's Ex commands, E1 to E4.
const FC3_BODY: &str = r#"
fc_grid_read "$FC_R0"
fc_palette "$FC_INC_QUERY"
fc_grid_read "$FC_P1"
fc_palette "$FC_DEC_QUERY"
fc_grid_read "$FC_P2"
fc_palette "$FC_INC_QUERY"
fc_palette "$FC_INC_QUERY"
fc_grid_read "$FC_P3"
fc_palette "$FC_RESET_QUERY"
fc_grid_read "$FC_P4"
fc_ex WolfIncreaseFontSize
fc_grid_read "$FC_E1"
fc_ex WolfDecreaseFontSize
fc_grid_read "$FC_E2"
fc_ex WolfIncreaseFontSize
fc_ex WolfIncreaseFontSize
fc_grid_read "$FC_E3"
fc_ex WolfResetFontSize
fc_grid_read "$FC_E4"
hsend quit
exit 0
"#;

/// **FC3. The palette's rows and the Ex commands of the three commands do what their chords
/// do.**
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | each query selects its command's title alone | premise, before launch |
/// | 2 | R0 is the grid at the launch size | premise |
/// | 3 | P1 to P4, from the palette, are the grids one up, at launch, two up and at launch | discriminator |
/// | 4 | E1 to E4, from the Ex commands, are the same | discriminator |
#[test]
fn the_font_size_commands_run_from_the_palette_and_neovim_under_cage() {
    const SMOKE: &str = "the_font_size_commands_run_from_the_palette_and_neovim_under_cage";
    assert_palette_queries_are_unique(SMOKE, &FC_QUERIES);

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    let files = FcFiles {
        dir: rt,
        tag: "fc3",
    };
    let r0 = files.fresh("r0.txt", SMOKE);
    let reads: Vec<PathBuf> = FC3_STEPS
        .iter()
        .map(|(label, _)| files.fresh(&format!("{label}.txt"), SMOKE))
        .collect();
    let out_png = rt.join("wolf_gnome_fc3_unused.png");

    let mut cmd = fc_command(FC3_BODY, &cwd, &runtime_dir, &out_png);
    cmd.env("FC_R0", &r0)
        .env("FC_INC_QUERY", FC_INC_QUERY)
        .env("FC_DEC_QUERY", FC_DEC_QUERY)
        .env("FC_RESET_QUERY", FC_RESET_QUERY);
    for ((label, _), path) in FC3_STEPS.iter().zip(&reads) {
        cmd.env(format!("FC_{label}"), path);
    }
    fc_run(SMOKE, cmd, rt, &out_png);

    let launch = smoke_font_pt();
    let got0 = fc_read_grid(&r0, SMOKE);
    let got: Vec<[i64; 4]> = reads.iter().map(|path| fc_read_grid(path, SMOKE)).collect();
    let want: Vec<[i64; 4]> = FC3_STEPS
        .iter()
        .map(|(_, steps)| fc_grid(launch + steps * FC_STEP_PT, 0.0))
        .collect();
    eprintln!("FC3 readings: R0 {got0:?}; {FC3_STEPS:?} read {got:?}, want {want:?}");

    assert_grid(
        SMOKE,
        "at launch (premise)",
        got0,
        fc_grid(launch, 0.0),
        launch,
    );
    for (((label, steps), got), want) in FC3_STEPS.iter().zip(got).zip(want) {
        assert_grid(
            SMOKE,
            &format!("at {label}, {steps} steps up from the launch size"),
            got,
            want,
            launch + steps * FC_STEP_PT,
        );
    }
}

// --- FC4: the primary menu -------------------------------------------------------------------

/// Body of [`the_primary_menu_lists_the_font_size_commands_under_cage`]: a click on the primary
/// menu's button, the pointer parked on the probe point, End, a capture, then Escape.
const FC4_BODY: &str = r#"
FC_MENU_SETTLE=1.5
hsend motion "$FC_MENU_X" "$FC_MENU_Y"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"
hsend motion "$PROBE_X" "$PROBE_Y"
sleep "$FC_MENU_SETTLE"
wtype -k End
sleep "$SETTLE"
grim "$OUT_PNG"
wtype -k Escape
sleep "$SETTLE"
hsend quit
exit 0
"#;

/// The centre of the primary menu's button, in output pixels: [`FC_MENU_BUTTON_RIGHT_INSET_PX`]
/// and half a button left of the output's right edge, and half a button below
/// [`PM_GROUP_TOP_PX`].
fn fc_menu_point() -> (i64, i64) {
    let width = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    (
        pixel_target(
            width - FC_MENU_BUTTON_RIGHT_INSET_PX - FC_MENU_BUTTON_W_PX / 2.0,
            "the menu button's centre x",
        ),
        pixel_target(
            PM_GROUP_TOP_PX + FC_MENU_BUTTON_H_PX / 2.0,
            "the menu button's centre y",
        ),
    )
}

/// **FC4. The primary menu lists Reset Font Size, Increase Font Size and Decrease Font Size.**
///
/// A click on the header bar's menu button opens its popover, End scrolls it to its end, and the
/// band right of the sidebar and below the header bar, where it opens, is OCRed. The buffer is
/// the launch's empty one, so nothing else in the band draws a term.
///
/// The popover is taller than the `cage` output, so it shows its first items to "Paste" when it
/// opens and from "Go to File…" to "Quit Wolf" after End, as measured on the menu without the
/// font size items, which follow "Toggle sidebar" and "Terminal".
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | the band reads [`FC4_OCR_OPEN`] and [`FC4_OCR_LAST`] | premise: the popover opened, at its end |
/// | 2 | it reads each of the three items | discriminator |
#[test]
fn the_primary_menu_lists_the_font_size_commands_under_cage() {
    const SMOKE: &str = "the_primary_menu_lists_the_font_size_commands_under_cage";

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[]);
    let files = FcFiles {
        dir: rt,
        tag: "fc4",
    };
    let out_png = files.fresh("menu.png", SMOKE);
    let band_png = files.fresh("menu_band.png", SMOKE);
    let (menu_x, menu_y) = fc_menu_point();

    let mut cmd = fc_command(FC4_BODY, &cwd, &runtime_dir, &out_png);
    cmd.env("FC_MENU_X", menu_x.to_string())
        .env("FC_MENU_Y", menu_y.to_string());
    fc_run(SMOKE, cmd, rt, &out_png);
    assert_png_present(SMOKE, &out_png);
    assert_inside_extents(
        SMOKE,
        "the menu button",
        (menu_x, menu_y),
        read_output_extents(rt, SMOKE),
    );

    let band = SampleRect {
        x0: pixel_index(OVERLAY_ORIGIN_X_EXPECTED, "the band's first column"),
        x1: pixel_index(
            exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED"),
            "the band's last column",
        ),
        y0: pixel_index(OVERLAY_ORIGIN_Y_EXPECTED, "the band's first row"),
        y1: pixel_index(
            exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED"),
            "the band's last row",
        ),
    };
    let raw = ocr_band_to_lowercase(&out_png, band, &band_png, SMOKE);
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    eprintln!(
        "FC4 readings: a click at ({menu_x}, {menu_y}); the band {band:?} of {} reads {text:?}",
        out_png.display()
    );

    assert!(
        text.contains(FC4_OCR_OPEN) && text.contains(FC4_OCR_LAST),
        "{SMOKE}: premise: the band below the header bar reads {text:?}, which must hold \
         {FC4_OCR_OPEN:?} and {FC4_OCR_LAST:?}. Neither means the click at ({menu_x}, {menu_y}) \
         opened no primary menu there, and the first alone that End left the popover short of \
         its end. Capture kept at {}, its band at {}",
        out_png.display(),
        band_png.display()
    );
    let missing: Vec<&str> = [FC4_OCR_RESET, FC4_OCR_INCREASE, FC4_OCR_DECREASE]
        .into_iter()
        .filter(|item| !text.contains(item))
        .collect();
    assert!(
        missing.is_empty(),
        "{SMOKE}: the open primary menu reads {text:?}, which lacks {missing:?} of the three \
         font size items. Capture kept at {}, its band at {}",
        out_png.display(),
        band_png.display()
    );
}

// --- FC5: a tab's own size, and a split's ----------------------------------------------------

/// FC5's first tab's file, selected at launch.
const FC5_FILE_A: &str = "fctaba.md";

/// FC5's second tab's file.
const FC5_FILE_B: &str = "fctabb.md";

/// Body of [`tabs_keep_their_own_font_size_and_a_split_takes_its_tabs_under_cage`]: R1a in tab
/// 1, `Ctrl+=` and R1b; a click on tab 2 and R2; a click on tab 1, `:WolfSplitVertical` and R1c,
/// the heights of both windows of tab 1.
const FC5_BODY: &str = r#"
sleep "$RESTORE_SETTLE"
sleep "$TABS_BAR_SETTLE"
fc_grid_read "$FC_R1A"
fc_chord equal
fc_grid_read "$FC_R1B"
click_tab "$TAB1_X" "$TAB_Y"
sleep "$FC_STEP_SETTLE"
fc_grid_read "$FC_R2"
click_tab "$TAB0_X" "$TAB_Y"
sleep "$FC_STEP_SETTLE"
fc_ex WolfSplitVertical
wtype -k Escape
wtype -- ":call writefile([printf('%d %d', winheight(1), winheight(2))], '$FC_R1C')"
wtype -k Return
wait_file "$FC_R1C" || exit 14
hsend quit
exit 0
"#;

/// **FC5. A step changes the selected tab's size alone, and a pane the tab gains after it is
/// at the tab's size.**
///
/// The planted window restores two tabs on a file each, under `native`, so the tab bar has a
/// row of its own and every expectation takes [`TAB_BAR_HEIGHT_EXPECTED`] off the pane area.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | R1a, tab 1 at launch, is the grid at the launch size | premise |
/// | 2 | R1b, tab 1 after `Ctrl+=`, is the grid one step up | discriminator |
/// | 3 | R2, tab 2 after it, is the grid at the launch size | discriminator |
/// | 4 | the two sizes give a pane different rows | premise: a split's size shows |
/// | 5 | each window of tab 1 after a vertical split has the rows one step up | discriminator |
#[test]
fn tabs_keep_their_own_font_size_and_a_split_takes_its_tabs_under_cage() {
    const SMOKE: &str = "tabs_keep_their_own_font_size_and_a_split_takes_its_tabs_under_cage";

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    let project = canonical(SMOKE, &cwd);
    plant_two_file_tabs(
        SMOKE,
        &cwd,
        &project,
        [(FC5_FILE_A, "# FC tab one"), (FC5_FILE_B, "# FC tab two")],
    );
    let files = FcFiles {
        dir: rt,
        tag: "fc5",
    };
    let r1a = files.fresh("r1a.txt", SMOKE);
    let r1b = files.fresh("r1b.txt", SMOKE);
    let r2 = files.fresh("r2.txt", SMOKE);
    let r1c = files.fresh("r1c.txt", SMOKE);
    let out_png = rt.join("wolf_gnome_fc5_unused.png");
    let (tab0_x, tab1_x, tab_y) = (two_tab_x(0), two_tab_x(1), tab_bar_y());

    let mut cmd = fc_command(FC5_BODY, &cwd, &runtime_dir, &out_png);
    cmd.env(
        "WOLF_CONFIG_DIR",
        titlebar_pinned_config_dir(&cwd, GTK_TITLEBAR_NATIVE),
    )
    .env("TAB0_X", tab0_x.to_string())
    .env("TAB1_X", tab1_x.to_string())
    .env("TAB_Y", tab_y.to_string())
    .env("FC_R1A", &r1a)
    .env("FC_R1B", &r1b)
    .env("FC_R2", &r2)
    .env("FC_R1C", &r1c);
    fc_run(SMOKE, cmd, rt, &out_png);
    let extents = read_output_extents(rt, SMOKE);
    for (label, point) in [
        ("tab 1's entry", (tab0_x, tab_y)),
        ("tab 2's entry", (tab1_x, tab_y)),
    ] {
        assert_inside_extents(SMOKE, label, point, extents);
    }

    let launch = smoke_font_pt();
    let stepped = launch + FC_STEP_PT;
    let want_launch = fc_grid(launch, TAB_BAR_HEIGHT_EXPECTED);
    let want_stepped = fc_grid(stepped, TAB_BAR_HEIGHT_EXPECTED);
    let got_1a = fc_read_grid(&r1a, SMOKE);
    let got_1b = fc_read_grid(&r1b, SMOKE);
    let got_2 = fc_read_grid(&r2, SMOKE);
    let split = read_ints(&r1c, 2, SMOKE);
    eprintln!(
        "FC5 readings: grids at {launch} and {stepped} pt {want_launch:?} {want_stepped:?}; R1a \
         {got_1a:?}, R1b {got_1b:?}, R2 {got_2:?}, R1c heights {split:?}"
    );

    assert_grid(
        SMOKE,
        "in tab 1 at launch (premise)",
        got_1a,
        want_launch,
        launch,
    );
    assert_grid(
        SMOKE,
        "in tab 1 after Ctrl+=",
        got_1b,
        want_stepped,
        stepped,
    );
    assert_grid(
        SMOKE,
        "in tab 2, selected after tab 1's Ctrl+=",
        got_2,
        want_launch,
        launch,
    );
    assert_ne!(
        want_stepped[1], want_launch[1],
        "{SMOKE}: premise: a pane's rows must differ between {launch} and {stepped} points, or a \
         split at the launch size could pass for one at the tab's"
    );
    assert_eq!(
        split,
        [want_stepped[1], want_stepped[1]],
        "{SMOKE}: after tab 1's Ctrl+= and a vertical split, its windows are {split:?} rows high, \
         and a full-height pane has {} rows at {stepped} points and {} at {launch}",
        want_stepped[1],
        want_launch[1]
    );
}

// --- FC6: a Manuscript page ------------------------------------------------------------------

/// The line FC6 writes between its launch-size reading and its step.
const FC6_STEP_MARKER: &str = "FC6_STEP";

/// Body of [`a_manuscript_preview_follows_a_font_size_step_under_cage`]: the document's preview
/// in Manuscript and B0, then `Ctrl+=` and page scripts with no key between, until one reads
/// another style than B0's or `FC_PAGE_POLLS` have run.
const FC6_BODY: &str = r#"
FC_PAGE_SETTLE=3.0
FC_THEME_SETTLE=4.0
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome font size smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

fc_last_answer() {
    grep -F -- "$SL_PREFIX" "$SL_LOG" | tail -n 1 | sed 's/^.* answer=//'
}

fc_ex "e $FC_DOC"
fc_ex WolfPreview
sleep "$FC_PAGE_SETTLE"
fc_ex WolfPreviewThemeManuscript
sleep "$FC_THEME_SETTLE"
page_script "$FC_SCRIPT"
fc_b0=$(fc_last_answer)
echo "$FC_STEP_MARKER" >&2
fc_chord equal
fc_n=0
while [ "$fc_n" -lt "$FC_PAGE_POLLS" ]; do
    page_script "$FC_SCRIPT"
    if [ "$(fc_last_answer)" != "$fc_b0" ]; then
        break
    fi
    fc_n=$((fc_n + 1))
done
hsend quit
exit 0
"#;

/// One FC6 reading of the page's body: its computed font size and line height, in CSS px.
#[derive(Debug, Clone, Copy)]
struct FcStyle {
    /// `getComputedStyle(document.body).fontSize`.
    font: f64,
    /// `getComputedStyle(document.body).lineHeight`.
    line: f64,
}

/// Every FC6 page-script answer in the cage log, before and after [`FC6_STEP_MARKER`].
fn fc6_answers(smoke: &str, rt: &Path) -> (Vec<FcStyle>, Vec<FcStyle>) {
    let path = rt.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{smoke}: could not read the cage log {}: {e}",
            path.display()
        )
    });
    let px = |value: &Value, line: &str| {
        value
            .as_str()
            .and_then(|v| v.strip_suffix("px"))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or_else(|| panic!("{smoke}: {line:?} holds {value} where a px length goes"))
    };
    let (mut before, mut after) = (Vec::new(), Vec::new());
    let mut stepped = false;
    for line in log.lines() {
        if line == FC6_STEP_MARKER {
            stepped = true;
        } else if let Some(body) = line.strip_prefix(SL_SCRIPT_PREFIX) {
            let (_, raw) = body.split_once(" answer=").unwrap_or_else(|| {
                panic!("{smoke}: the page-script line {line:?} has no answer: the script failed")
            });
            let value: Value = serde_json::from_str(raw)
                .unwrap_or_else(|e| panic!("{smoke}: the answer of {line:?} is no JSON: {e}"));
            let style = FcStyle {
                font: px(&value["font"], line),
                line: px(&value["line"], line),
            };
            if stepped {
                after.push(style);
            } else {
                before.push(style);
            }
        }
    }
    (before, after)
}

/// Asserts `got` is the cell at `pt` points, its `size_px` and `cell_h` in CSS px.
fn assert_style(smoke: &str, when: &str, got: FcStyle, pt: f64) {
    let cell = cell_metrics_at(pt);
    assert!(
        (got.font - cell.size_px).abs() <= FC6_STYLE_TOLERANCE_PX
            && (got.line - cell.cell_h).abs() <= FC6_STYLE_TOLERANCE_PX,
        "{smoke}: {when}, the page's body reads font size {} px and line height {} px, and the \
         cell at {pt} points is {} px on {} px lines, within {FC6_STYLE_TOLERANCE_PX} px",
        got.font,
        got.line,
        cell.size_px,
        cell.cell_h
    );
}

/// **FC6. A Manuscript preview's text takes the cell of a step, with no key after it.**
///
/// The document's preview is shown in Manuscript in the launch pane, and its body's computed
/// font size and line height are read through the page-script action, B0 before `Ctrl+=` and
/// B1, the last reading after it.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | B0 is the launch cell's font size and cell height | premise |
/// | 2 | B1 is the cell's one step up | discriminator |
#[test]
fn a_manuscript_preview_follows_a_font_size_step_under_cage() {
    const SMOKE: &str = "a_manuscript_preview_follows_a_font_size_step_under_cage";

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(FC6_DOC_FILE, FC6_DOC_BODY)]);
    let files = FcFiles {
        dir: rt,
        tag: "fc6",
    };
    let script = files.fresh("style.js", SMOKE);
    std::fs::write(&script, FC6_SCRIPT)
        .unwrap_or_else(|e| panic!("{SMOKE}: failed to write {}: {e}", script.display()));
    let out_png = rt.join("wolf_gnome_fc6_unused.png");

    let mut cmd = fc_command(
        &format!("{SL_HELPERS}\n{FC6_BODY}"),
        &cwd,
        &runtime_dir,
        &out_png,
    );
    let env: [(&str, OsString); 9] = [
        (SMOKE_PAGE_SCRIPT_ENV, "1".into()),
        ("SL_APP_ID", TM_APP_ID.into()),
        ("SL_APP_PATH", TM_APP_PATH.into()),
        ("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION.into()),
        ("SL_PREFIX", SL_SCRIPT_PREFIX.into()),
        ("SL_LOG", rt.join(CAGE_LOG_NAME).into()),
        ("FC_DOC", FC6_DOC_FILE.into()),
        ("FC_SCRIPT", script.clone().into()),
        ("FC_PAGE_POLLS", FC6_PAGE_POLLS.into()),
    ];
    cmd.envs(env).env("FC_STEP_MARKER", FC6_STEP_MARKER);
    fc_run(SMOKE, cmd, rt, &out_png);

    let (before, after) = fc6_answers(SMOKE, rt);
    eprintln!("FC6 readings: before the step {before:?}; after it {after:?}");
    let b0 = *before.first().unwrap_or_else(|| {
        panic!("{SMOKE}: precondition: the cage log holds no page-script answer before the step")
    });
    let b1 = *after.last().unwrap_or_else(|| {
        panic!("{SMOKE}: precondition: the cage log holds no page-script answer after the step")
    });
    let launch = smoke_font_pt();
    assert_style(SMOKE, "at the launch size (premise)", b0, launch);
    assert_style(
        SMOKE,
        &format!(
            "after Ctrl+= and {} page scripts with no key between",
            after.len()
        ),
        b1,
        launch + FC_STEP_PT,
    );
}

// --- FC7: a press after a step ---------------------------------------------------------------

/// Body of [`a_press_after_a_font_size_step_lands_on_its_cell_under_cage`]: the probe click at
/// the launch size and POS0, then `Ctrl+=`, Escape, a press at `$TARGET_X`, `$TARGET_Y` and POS1.
/// Each readback is `line('.') col('.') line('w0') winwidth(0) winheight(0)`.
const FC7_BODY: &str = r#"
fill_buffer

fc_cursor() {
    wtype -- ":call writefile([printf('%d %d %d %d %d', line('.'), col('.'), line('w0'), winwidth(0), winheight(0))], '$1')"
    wtype -k Return
    wait_file "$1" || exit 14
}

hsend motion "$PROBE_X" "$PROBE_Y"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"
sleep "$SETTLE"
fc_cursor "$FC_POS0"
fc_chord equal
wtype -k Escape
sleep "$SETTLE"
hsend motion "$TARGET_X" "$TARGET_Y"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"
sleep "$SETTLE"
fc_cursor "$FC_POS1"
grim "$OUT_PNG"
hsend quit
exit 0
"#;

/// **FC7. A press after a step lands on the cell of the new size under it.**
///
/// The target's origin cannot come from a probe click at the launch size: the probe fixes the
/// grid's corner only to within a launch cell, about as wide as a cell one step up. So the
/// corner at each size is `editor_inset::grid_rect` of the pane area, and the probe click at the
/// launch size asserts it, as the cell the corner puts under the probe point. The target is the
/// centre of [`FC7_TARGET`]'s cell at the size one step up.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | the probe lands where the launch size's corner and cell put it, in its band | premise |
/// | 2 | the fixture fits the grid one step up, and the target is on it | premise |
/// | 3 | the launch cell maps the target pixel to another cell | premise: the size shows |
/// | 4 | the press leaves the view at its first line | premise |
/// | 5 | the press puts the cursor on [`FC7_TARGET`] | discriminator |
#[test]
fn a_press_after_a_font_size_step_lands_on_its_cell_under_cage() {
    const SMOKE: &str = "a_press_after_a_font_size_step_lands_on_its_cell_under_cage";

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    let files = FcFiles {
        dir: rt,
        tag: "fc7",
    };
    let pos0 = files.fresh("pos0.txt", SMOKE);
    let pos1 = files.fresh("pos1.txt", SMOKE);
    let out_png = files.fresh("press.png", SMOKE);

    let launch = smoke_font_pt();
    let stepped = launch + FC_STEP_PT;
    let (cell_launch, cell_stepped) = (cell_metrics_at(launch), cell_metrics_at(stepped));
    let (origin_launch, origin_stepped) = (fc_grid_origin(launch), fc_grid_origin(stepped));
    let (line, col) = FC7_TARGET;
    let target = (
        pixel_target(
            origin_stepped.0 + (exact_f64(col, "the target column") - 0.5) * cell_stepped.cell_w,
            "the target x",
        ),
        pixel_target(
            origin_stepped.1 + (exact_f64(line, "the target line") - 0.5) * cell_stepped.cell_h,
            "the target y",
        ),
    );
    let grid_stepped = fc_grid(stepped, 0.0);
    let under_stepped = fc_cell_under(
        target,
        origin_stepped,
        (cell_stepped.cell_w, cell_stepped.cell_h),
    );
    let under_launch_cell = fc_cell_under(
        target,
        origin_stepped,
        (cell_launch.cell_w, cell_launch.cell_h),
    );
    assert_eq!(
        under_stepped, FC7_TARGET,
        "{SMOKE}: premise: the target pixel {target:?} must be on cell {FC7_TARGET:?} of the grid \
         at {stepped} points, whose corner is {origin_stepped:?}; it is on {under_stepped:?}"
    );
    assert!(
        grid_stepped[0] > FIXTURE_LINE_WIDTH
            && line <= grid_stepped[1]
            && col <= FIXTURE_LINE_WIDTH,
        "{SMOKE}: premise: the grid at {stepped} points, {grid_stepped:?}, must be wider than the \
         {FIXTURE_LINE_WIDTH}-character fixture, so no line wraps, and hold {FC7_TARGET:?} on a \
         fixture line"
    );
    assert!(
        under_launch_cell != FC7_TARGET && under_launch_cell.1 <= FIXTURE_LINE_WIDTH,
        "{SMOKE}: premise: the launch cell must map the target pixel {target:?} to another cell \
         than {FC7_TARGET:?} on a fixture line, or a press mapped with it could pass; it maps it \
         to {under_launch_cell:?}"
    );

    let target_x = target.0.to_string();
    let target_y = target.1.to_string();
    let mut cmd = fc_command(FC7_BODY, &cwd, &runtime_dir, &out_png);
    cmd.env("FC_POS0", &pos0)
        .env("FC_POS1", &pos1)
        .env("TARGET_X", &target_x)
        .env("TARGET_Y", &target_y);
    fc_run(SMOKE, cmd, rt, &out_png);
    let extents = read_output_extents(rt, SMOKE);
    assert_inside_extents(SMOKE, "the target", target, extents);

    let raw0 = read_readback(&pos0, SMOKE);
    let got0 = read_ints(&pos0, 5, SMOKE);
    let got1 = read_ints(&pos1, 5, SMOKE);
    let probe = (got0[0], got0[1]);
    let probe_model = fc_cell_under(
        (i64::from(PROBE_X), i64::from(PROBE_Y)),
        origin_launch,
        (cell_launch.cell_w, cell_launch.cell_h),
    );
    eprintln!(
        "FC7 readings: corners at {launch} and {stepped} pt {origin_launch:?} {origin_stepped:?}; \
         the probe on {probe_model:?} by the corner; target {target:?} on {under_stepped:?} at \
         {stepped} pt and {under_launch_cell:?} by the launch cell; POS0 {got0:?}, POS1 {got1:?}"
    );

    assert_probe_cell_and_pane_origin(SMOKE, probe, &cell_launch, extents, &out_png, &raw0);
    assert_eq!(
        probe, probe_model,
        "{SMOKE}: premise: the probe click landed on {probe:?}, and the launch size's corner \
         {origin_launch:?} puts {probe_model:?} under ({PROBE_X}, {PROBE_Y}), so the corner the \
         target is taken from is not the grid's"
    );
    assert_fixture_fits(SMOKE, (got0[3], got0[4]), got0[0], 0);
    assert_eq!(
        got1[2], 1,
        "{SMOKE}: premise: after the press the view's first line is {}, not 1, so the target's \
         screen row is another buffer line",
        got1[2]
    );
    assert_eq!(
        (got1[0], got1[1]),
        FC7_TARGET,
        "{SMOKE}: the press at {target:?} after Ctrl+= put the cursor on {:?}. The cell at \
         {stepped} points puts {FC7_TARGET:?} under it, and the launch cell {under_launch_cell:?}",
        (got1[0], got1[1])
    );
}

// --- FC8: a step at the bound ----------------------------------------------------------------

/// Body of [`a_font_size_step_at_a_bound_changes_nothing_under_cage`]: R0 at the bound, then
/// `Ctrl+-` and R1, then `Ctrl+=` and R2.
const FC8_BODY: &str = r#"
fc_grid_read "$FC_R0"
fc_chord minus
fc_grid_read "$FC_R1"
fc_chord equal
fc_grid_read "$FC_R2"
hsend quit
exit 0
"#;

/// **FC8. A step down at the smallest size changes nothing, and a step up from it does.**
///
/// The app launches at [`FC_MIN_PT`], through a `WOLF_FONT_PT` set after the shared one. The
/// premise that it did reads R0's columns, which only the cell's width sets: [`fc_grid`]'s rows
/// of a pane at this size lie within a pixel of a row's boundary, so R1 is compared with R0.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | R0's pane and outer columns are the bound's | premise |
/// | 2 | the grid a step below the bound differs from R0 | premise: a step past it shows |
/// | 3 | R1, after `Ctrl+-`, is R0 | discriminator |
/// | 4 | R2, after `Ctrl+=`, is the grid one step above the bound | discriminator |
#[test]
fn a_font_size_step_at_a_bound_changes_nothing_under_cage() {
    const SMOKE: &str = "a_font_size_step_at_a_bound_changes_nothing_under_cage";

    let runtime_dir = require_smoke_env();
    let rt: &Path = &runtime_dir;
    let cwd = make_temp_cwd();
    let files = FcFiles {
        dir: rt,
        tag: "fc8",
    };
    let reads: Vec<PathBuf> = (0..3)
        .map(|k| files.fresh(&format!("r{k}.txt"), SMOKE))
        .collect();
    let out_png = rt.join("wolf_gnome_fc8_unused.png");

    let mut cmd = fc_command(FC8_BODY, &cwd, &runtime_dir, &out_png);
    for (k, path) in reads.iter().enumerate() {
        cmd.env(format!("FC_R{k}"), path);
    }
    cmd.env("WOLF_FONT_PT", FC_MIN_PT_ENV);
    fc_run(SMOKE, cmd, rt, &out_png);

    let [below, at, above] =
        [FC_MIN_PT - FC_STEP_PT, FC_MIN_PT, FC_MIN_PT + FC_STEP_PT].map(|pt| fc_grid(pt, 0.0));
    let got: Vec<[i64; 4]> = reads.iter().map(|path| fc_read_grid(path, SMOKE)).collect();
    eprintln!(
        "FC8 readings: grids at {}, {FC_MIN_PT} and {} pt {:?}; R0 to R2 {got:?}",
        FC_MIN_PT - FC_STEP_PT,
        FC_MIN_PT + FC_STEP_PT,
        [below, at, above]
    );

    assert_eq!(
        (got[0][0], got[0][2]),
        (at[0], at[2]),
        "{SMOKE}: premise: at launch the pane and outer columns are {:?}, and the cell at \
         {FC_MIN_PT} points gives {:?}, so the app did not launch at the bound",
        (got[0][0], got[0][2]),
        (at[0], at[2])
    );
    assert_ne!(
        below, got[0],
        "{SMOKE}: premise: the grid a step below the bound must differ from R0, or a step past \
         it could pass for none"
    );
    assert_eq!(
        got[1], got[0],
        "{SMOKE}: after Ctrl+- at the bound Neovim reads {:?}, and at launch {:?}; the grid a \
         step below the bound is {below:?}",
        got[1], got[0]
    );
    assert_grid(
        SMOKE,
        "after Ctrl+- and Ctrl+=",
        got[2],
        above,
        FC_MIN_PT + FC_STEP_PT,
    );
}

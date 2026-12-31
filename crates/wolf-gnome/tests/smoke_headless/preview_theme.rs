//! The preview theme smokes: the header bar's preview theme control
//! (`specs/window-toolbar.md#the-preview-theme-control`), the theme a pane's page takes and what
//! a theme's load does (`specs/preview.md#loading-a-page`).
//!
//! TC launches the app and reads the control off captures: its place and its look, read against
//! the bar's background as `pane_mode_toggles.rs` reads the pane mode group, and the theme it
//! shows by OCR. TD runs no app: it runs this binary again inside a cage of its own, on the
//! `#[ignore]`d payload [`preview_theme_dropdown_payload`], which builds the control and writes
//! what it answers.
//!
//! GT1, GT2 and GT3 read the page of a pane that edits in place through the test-only
//! page-script action and the active-range log, as `edit_in_place_search` does, and each test's
//! doc tables its own legs.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_core::PreviewTheme;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::page_presentation::ACTIVE_RANGE_LOG_ENV;
use wolf_gnome::preview_theme_ui::{self, PreviewThemeDropDown};

use super::edit_in_place_frames::{
    fr_text, near, FrLine, FrLog, FR_HELPERS, FR_PAGE_SETTLE, FR_TOLERANCE_PX,
};
use super::edit_in_place_view::{SlLog, GK_PAGE_SCRIPT_EXIT, SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{tab_bar_y, two_tab_x, Evidence, EXTRAS_HELPERS};
use super::header_bar::hb_dominant;
use super::ink::channel_distance;
use super::pane_drag::{assert_side_by_side, read_layout, require, DragModel, Points, PD_HELPERS};
use super::pane_mode_toggles::{
    pm_bar_span, pm_f64, pm_group_rows, pm_group_x0, pm_ink_runs, pm_toggle_x, PM_GROUP_SLACK_PX,
    PM_GROUP_TOP_PX, PM_LOOK_Y_PX,
};
use super::preview_trust::pt_check;
use super::recovery::with_nvim_pid_helper;
use super::sidebar_toggles::{tg_click_y, TG_BAR_SPACING_PX};
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

// --- The header bar's preview theme control --------------------------------------------------

/// The Markdown file TC opens. Its name carries no asserted OCR term.
pub(crate) const TC_FILE: &str = "tcdoc.md";

/// The whole content of [`TC_FILE`].
const TC_FILE_BODY: &str = "# Theme control\n\nA paragraph to show.";

/// TC's readback after the list closed with no choice, under the cage's runtime directory. Its
/// path is typed into the command line.
pub(crate) const TC_N1_NAME: &str = "wolf_gnome_tc_n1.txt";

/// TC's readback after a choice, as [`TC_N1_NAME`] is.
pub(crate) const TC_N2_NAME: &str = "wolf_gnome_tc_n2.txt";

/// What the control reads while it shows Traditional: its title, lowercased as OCR is read.
pub(crate) const TC_OCR_TRADITIONAL: &str = "traditional";

/// What the control reads while it shows Modern, as [`TC_OCR_TRADITIONAL`] is.
pub(crate) const TC_OCR_MODERN: &str = "modern";

/// What the control reads while it shows Manuscript, as [`TC_OCR_TRADITIONAL`] is.
pub(crate) const TC_OCR_MANUSCRIPT: &str = "manuscript";

/// TC's captures, under `XDG_RUNTIME_DIR`; the scenario appends the index and `.png`.
const TC_SHOT_PREFIX: &str = "wolf_gnome_tc_";

/// How many captures TC takes.
const TC_SHOTS: usize = 9;

/// The control's width under `cage`, as a probe of the pinned GTK measured it with the smokes'
/// GTK settings: a homogeneous stack of every theme's title, the widest of which is
/// Manuscript's, with the dropdown's arrow and padding.
const TC_WIDTH_PX: f64 = 135.0;

/// The columns of the control's look band, counted from its left edge: inside the button's
/// background, clear of its rounded end and left of its title.
const TC_LOOK_X_PX: (f64, f64) = (4.0, 9.0);

/// TC's readings, in order, and whether each sets the probe.
const TC_READINGS: [(&str, bool); 4] = [("R1", true), ("R2", false), ("R3", false), ("R4", false)];

/// The markers [`TC_BODY`] writes to stderr, in order; each splits the cage log.
const TC_MARKERS: [&str; 4] = [
    "TC_M1_PREVIEW",
    "TC_M2_DISMISSED",
    "TC_M3_CHOSEN",
    "TC_M4_IN_PLACE",
];

/// What TC's exit codes mean, for failure messages.
const TC_CODES: &str = "Exit 14: New Tab started no second Neovim. 16: a page script did not \
     run: gdbus is not on PATH, its org.gtk.Actions.Activate of the page-script action exited \
     non-zero, or the app logged no further answer line. 29: Neovim did not answer readback N1, \
     after the list closed with no choice. 30: Neovim did not answer readback N2, after a \
     choice.";

/// The shell helpers of the bodies that use the control, placed after [`EXTRAS_HELPERS`]:
/// `tc_open` opens its list with a click at `$TC_X`, `$TC_Y` and parks the pointer on the probe
/// point, so no hover look or tooltip reaches a capture; `tc_dismiss` closes the list with no
/// choice; `tc_choose_last` chooses the list's last theme, Manuscript, and waits for its load.
///
/// A list opened before any key shows its focus at its first key, and moves it from the next.
/// So `tc_dismiss` sends a second Escape, which the pane takes when the first closed the list,
/// and `tc_choose_last` sends End twice, which lands on the last row either way.
const TC_HELPERS: &str = r#"
# The list's popup, before its first key.
TC_MENU_SETTLE=1.0
# A page's full load in the chosen theme; see THEME_SETTLE in extras.rs.
TC_THEME_SETTLE=4.0

tc_open() {
    hsend motion "$TC_X" "$TC_Y"
    hsend press "$BTN_LEFT"
    hsend release "$BTN_LEFT"
    hsend motion "$PROBE_X" "$PROBE_Y"
    sleep "$TC_MENU_SETTLE"
}

tc_dismiss() {
    tc_open
    wtype -k Escape
    sleep "$SETTLE"
    wtype -k Escape
    sleep "$SETTLE"
}

tc_choose_last() {
    tc_open
    wtype -k End
    sleep "$SETTLE"
    wtype -k End
    sleep "$SETTLE"
    wtype -k Return
    sleep "$TC_THEME_SETTLE"
}
"#;

/// Body of [`theme_control_follows_the_pane_and_loads_its_choice_under_cage`], appended to
/// [`POINTER_PREAMBLE`], `recovery::with_nvim_pid_helper`'s helper, [`EXTRAS_HELPERS`],
/// [`FR_HELPERS`], [`SL_HELPERS`] and [`TC_HELPERS`].
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and 40
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `14` | — | New Tab started no second Neovim, as `wait_nvim_count` exits |
/// | `16` | a reading | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
/// | `29` | N1 | Neovim did not answer after the list closed with no choice |
/// | `30` | N2 | Neovim did not answer after a choice |
const TC_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome theme smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $TC_DOC"
grim "${TC_SHOT}0.png"

nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
page_script "$EIT_R1"
echo TC_M1_PREVIEW >&2
grim "${TC_SHOT}1.png"

tc_dismiss
read_back "$TC_N1" "[win_getid()]" 29
page_script "$EIT_R2"
echo TC_M2_DISMISSED >&2
grim "${TC_SHOT}2.png"

tc_choose_last
read_back "$TC_N2" "[win_getid()]" 30
page_script "$EIT_R3"
echo TC_M3_CHOSEN >&2
grim "${TC_SHOT}3.png"

nvim_ex "WolfEdit"
sleep "$SETTLE"
grim "${TC_SHOT}4.png"

nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
page_script "$EIT_R4"
echo TC_M4_IN_PLACE >&2
grim "${TC_SHOT}5.png"

wtype -M ctrl -M shift -k t -m shift -m ctrl
wait_nvim_count 2 14 "after New Tab"
sleep "$TABS_BAR_SETTLE"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
nvim_ex "WolfPreviewThemeModern"
sleep "$TC_THEME_SETTLE"
grim "${TC_SHOT}6.png"

click_tab "$TC_TAB0_X" "$TC_TAB_Y"
grim "${TC_SHOT}7.png"

click_tab "$TC_TAB1_X" "$TC_TAB_Y"
grim "${TC_SHOT}8.png"

hsend quit
exit 0
"#;

/// The control's left edge in output pixels: [`TG_BAR_SPACING_PX`] and [`TC_WIDTH_PX`] left of
/// the pane mode group's.
fn tc_x0() -> f64 {
    pm_group_x0() - TG_BAR_SPACING_PX - TC_WIDTH_PX
}

/// The control's click point: its centre, on the header buttons' centre row.
fn tc_click_point() -> (i64, i64) {
    (
        pixel_target(tc_x0() + TC_WIDTH_PX / 2.0, "the control's centre"),
        pixel_target(tg_click_y(), "the header buttons' centre row"),
    )
}

/// The control's band, its width over the group's rows, which OCR reads.
fn tc_band() -> SampleRect {
    let rows = pm_group_rows();
    SampleRect {
        x0: pixel_index(tc_x0(), "the control's first column"),
        x1: pixel_index(tc_x0() + TC_WIDTH_PX, "the control's last column"),
        y0: rows.y0,
        y1: rows.y1,
    }
}

/// The control's look band: [`TC_LOOK_X_PX`] into it, over a toggle's look rows.
fn tc_look_band() -> SampleRect {
    SampleRect {
        x0: pixel_index(tc_x0() + TC_LOOK_X_PX.0, "the look's first column"),
        x1: pixel_index(tc_x0() + TC_LOOK_X_PX.1, "the look's last column"),
        y0: pixel_index(PM_GROUP_TOP_PX + PM_LOOK_Y_PX.0, "the look's first row"),
        y1: pixel_index(PM_GROUP_TOP_PX + PM_LOOK_Y_PX.1, "the look's last row"),
    }
}

/// One capture's reading of the control: its band's text by OCR, its look and the bar's
/// background.
#[derive(Debug)]
struct TcReading {
    text: String,
    look: Rgb8,
    bar: Rgb8,
}

impl TcReading {
    /// Reads capture `k` at `shot`, cropping the control's band beside it.
    fn read(shot: &Path, k: usize, smoke: &str) -> TcReading {
        assert_png_present(smoke, shot);
        let capture = decode_capture(shot, smoke, &format!("C{k}"));
        let crop = shot.with_file_name(format!("{TC_SHOT_PREFIX}{k}_control.png"));
        TcReading {
            text: ocr_band_to_lowercase(shot, tc_band(), &crop, smoke),
            look: hb_dominant(&capture, tc_look_band(), "the control's look band").0,
            bar: hb_dominant(&capture, pm_bar_span(), "the bar's span right of the title").0,
        }
    }

    /// How far the look lies from the bar's background, by its largest channel difference.
    fn contrast(&self) -> u8 {
        channel_distance(self.look, self.bar)
    }
}

/// **TC. The header bar's preview theme control stands left of the pane mode group and shows
/// the active pane's theme, disabled over an Edit pane and enabled over a page; a choice from it
/// loads the page in that theme, the keys stay the pane's once its list closes, and it shows the
/// selected tab's pane** (`specs/window-toolbar.md#the-preview-theme-control`).
///
/// ## The scenario
///
/// Two tabs under `gtk-titlebar-style: native`, since it clicks the tab bar's row, with
/// `ACTIVE_RANGE_LOG_ENV` and [`SMOKE_PAGE_SCRIPT_ENV`] set. [`TC_BODY`] opens [`TC_FILE`] in the
/// lone pane P of a fresh state directory, whose default is Traditional; C0. `:WolfPreview`;
/// R1, M1, C1. The list opened and closed with no choice; N1, R2, M2, C2. Manuscript chosen;
/// N2, R3, M3, C3. `:WolfEdit`; C4. `:WolfEditInPlace`; R4, M4, C5. New Tab, whose empty tab
/// previews and runs `:WolfPreviewThemeModern`; C6. A click on tab 1; C7. A click on tab 2; C8.
///
/// Each capture is read in the control's band: OCR of the theme it shows, and its look, the
/// dominant colour of a band in its margin, clear of its title. A disabled control is dimmed, so
/// its look lies nearer the bar's background than an enabled one's. N1 and N2 read
/// `[win_getid()]`, typed into the command line.
///
/// ## Assertions
///
/// TC3 panics first, since every later step follows the list's close. Preconditions panic next.
/// The other assertions are each evaluated and collected, and the test fails at the end listing
/// every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | TC3 | N1 and N2 were written: the keys reached Neovim after the list closed with no choice and after a choice | behaviour |
/// | — | the scenario ran; every capture exists; the markers are in order; each reading has one answer from P's window | precondition |
/// | — | R1's face is Traditional's alone; R2's probe, which R1 set, is kept and its face is Traditional's alone; C2 reads Traditional with C1's look: the list closed with no choice changed nothing | premise |
/// | TC0 | C1: the run of ink holding the control's centre starts within [`PM_GROUP_SLACK_PX`] of its left edge and ends within it of [`TC_WIDTH_PX`] further, and the run holding the group's middle toggle starts within it of the group's left edge | behaviour |
/// | TC1 | C0 and C1 read Traditional, and C0's look differs from C1's and lies nearer the bar's background | behaviour |
/// | TC2 | R3's probe is gone and its face is Manuscript's alone; C3 reads Manuscript with C1's look | behaviour |
/// | TC4 | C4, the Edit pane's, reads Manuscript with C0's look | behaviour |
/// | TC5 | C5, the Edit in place pane's, reads Manuscript with C1's look; R4's face is Manuscript's alone | behaviour |
/// | TC6 | C6 reads Modern, C7 Manuscript and C8 Modern, each with C1's look | behaviour |
///
/// ## Premises
///
/// A probe of the pinned GTK under `cage` measured that the list opened by a click takes the
/// keys, that End moves to its last row and Return chooses it, that an Escape closes it once
/// the list shows its focus, and that a widget given the keys from the list's `closed` keeps
/// them. It also measured the control's width, [`TC_WIDTH_PX`], and that a disabled control's
/// button lies nearer the bar's background than an enabled one's.
#[test]
fn theme_control_follows_the_pane_and_loads_its_choice_under_cage() {
    const SMOKE: &str = "theme_control_follows_the_pane_and_loads_its_choice_under_cage";

    assert_eq!(
        (TC_OCR_TRADITIONAL, TC_OCR_MODERN, TC_OCR_MANUSCRIPT),
        (
            PreviewTheme::Traditional.title().to_lowercase().as_str(),
            PreviewTheme::Modern.title().to_lowercase().as_str(),
            PreviewTheme::Manuscript.title().to_lowercase().as_str()
        ),
        "{SMOKE}: premise: the OCR terms must be the themes' titles, lowercased as OCR is read, \
         or the control's band is read for words it never draws; left is the terms"
    );
    let themes = wolf_core::PaneLayout::default().themes();
    assert_eq!(
        themes.last(),
        Some(&PreviewTheme::Manuscript),
        "{SMOKE}: premise: Manuscript must be the last of core's themes {themes:?}, the row End \
         reaches in the control's list"
    );

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(TC_FILE, TC_FILE_BODY)]);
    let n1 = runtime_dir.join(TC_N1_NAME);
    let n2 = runtime_dir.join(TC_N2_NAME);
    let shots: Vec<PathBuf> = (0..TC_SHOTS)
        .map(|k| runtime_dir.join(format!("{TC_SHOT_PREFIX}{k}.png")))
        .collect();
    for path in shots.iter().chain([&n1, &n2]) {
        clear_evidence(path, SMOKE);
    }
    let (click_x, click_y) = tc_click_point();

    let body = with_nvim_pid_helper(&format!(
        "{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{TC_HELPERS}\n{TC_BODY}"
    ));
    let last = &shots[TC_SHOTS - 1];
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, last);
    eit_env(SMOKE, "tc", &mut cmd, &runtime_dir, &TC_READINGS);
    cmd.env(
        "WOLF_CONFIG_DIR",
        titlebar_pinned_config_dir(&cwd, GTK_TITLEBAR_NATIVE),
    )
    .env("TC_DOC", TC_FILE)
    .env("TC_SHOT", runtime_dir.join(TC_SHOT_PREFIX))
    .env("TC_N1", &n1)
    .env("TC_N2", &n2)
    .env("TC_X", click_x.to_string())
    .env("TC_Y", click_y.to_string())
    .env("TC_TAB0_X", two_tab_x(0).to_string())
    .env("TC_TAB1_X", two_tab_x(1).to_string())
    .env("TC_TAB_Y", tab_bar_y().to_string());
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless theme control scenario");

    // --- TC3, first: every later step follows the list's close ----------------------------
    for (path, after) in [
        (&n1, "the list closed with no choice"),
        (&n2, "a choice from the list"),
    ] {
        assert!(
            path.exists(),
            "{SMOKE}: TC3: the readback {} was never written after {after}, and the scenario \
             exited {status}: the keys typed into the command line after the list closed did \
             not reach Neovim, so they did not go back to the pane. {TC_CODES}",
            path.display()
        );
    }
    if !eit_leg_exit(status) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, last);
    }
    let extents = read_output_extents(&cwd, SMOKE);
    assert_inside_extents(SMOKE, "the control's centre", (click_x, click_y), extents);

    // --- Preconditions -------------------------------------------------------------------
    let files: Vec<&PathBuf> = shots.iter().chain([&n1, &n2]).collect();
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &files,
        codes: TC_CODES,
    };
    evidence.require(&files, "every leg");
    let p_win = eit_win(&n1, SMOKE);
    let log = SlLog::read(SMOKE, &runtime_dir, &TC_MARKERS);
    log.print(SMOKE);
    let [r1, r2, r3, r4] = TC_READINGS.map(|(label, _)| eit_answer(SMOKE, &log, label, p_win, "P"));
    let readings: Vec<TcReading> = shots
        .iter()
        .enumerate()
        .map(|(k, shot)| TcReading::read(shot, k, SMOKE))
        .collect();
    for (k, reading) in readings.iter().enumerate() {
        println!(
            "{SMOKE} readings: C{k} reads {:?}, its look {:?} against the bar's {:?}, contrast {}",
            reading.text,
            reading.look,
            reading.bar,
            reading.contrast()
        );
    }
    println!("{SMOKE} readings: P {p_win}; R1 {r1:?}; R2 {r2:?}; R3 {r3:?}; R4 {r4:?}");

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    pt_check(
        &mut failures,
        "premise",
        r1.themes() == [PreviewTheme::Traditional]
            && r2.probe == "kept"
            && r2.themes() == [PreviewTheme::Traditional],
        || {
            format!(
                "premise: the preview's first page must be in Traditional, the default of a \
                 fresh state directory, and the list closed with no choice must load nothing; \
                 R1 is {r1:?} and R2 {r2:?}"
            )
        },
    );
    let c1 = decode_capture(&shots[1], SMOKE, "C1");
    let bar = pm_bar_span();
    let runs = pm_ink_runs(&c1, bar.x0, readings[1].bar);
    let run_at = |x: usize| runs.iter().copied().find(|&(a, b)| (a..=b).contains(&x));
    let control = run_at(pixel_index(
        tc_x0() + TC_WIDTH_PX / 2.0,
        "the control's centre",
    ));
    let group = run_at(pixel_index(pm_toggle_x(1), "the group's middle toggle"));
    let near_px = |at: usize, want: f64| (pm_f64(at) - want).abs() <= PM_GROUP_SLACK_PX;
    pt_check(
        &mut failures,
        "TC0",
        control.is_some_and(|(a, b)| near_px(a, tc_x0()) && near_px(b + 1, tc_x0() + TC_WIDTH_PX))
            && group.is_some_and(|(a, _)| near_px(a, pm_group_x0())),
        || {
            format!(
                "in C1 the run of ink holding the control's centre is {control:?}, which must \
                 start within {PM_GROUP_SLACK_PX} px of x = {} and end within it of x = {}, and \
                 the one holding the group's middle toggle is {group:?}, which must start within \
                 it of x = {}. None means nothing is drawn there; a control run elsewhere means \
                 it is not packed left of the group. Ink runs of the group's rows: {runs:?}",
                tc_x0(),
                tc_x0() + TC_WIDTH_PX,
                pm_group_x0()
            )
        },
    );
    let (c0_look, c1_look) = (&readings[0], &readings[1]);
    pt_check(
        &mut failures,
        "TC1",
        c0_look.text.contains(TC_OCR_TRADITIONAL)
            && c0_look.look != c1_look.look
            && c0_look.contrast() < c1_look.contrast(),
        || {
            format!(
                "over the Edit pane C0 must read {TC_OCR_TRADITIONAL:?}, the default a pane with \
                 no theme shows, and its look must differ from C1's over the preview and lie \
                 nearer the bar's background: disabled there and enabled here. C0 is {c0_look:?} \
                 with contrast {}, C1 {c1_look:?} with contrast {}",
                c0_look.contrast(),
                c1_look.contrast()
            )
        },
    );
    let shows = |failures: &mut Vec<String>, id: &str, k: usize, term: &str, look: Rgb8| {
        let reading = &readings[k];
        pt_check(
            failures,
            id,
            reading.text.contains(term) && reading.look == look,
            || {
                format!(
                    "C{k} must read {term:?} with the look {look:?}; it is {reading:?}. The crop \
                     is beside {}.",
                    shots[k].display()
                )
            },
        );
    };
    shows(&mut failures, "TC1", 1, TC_OCR_TRADITIONAL, c1_look.look);
    shows(
        &mut failures,
        "premise",
        2,
        TC_OCR_TRADITIONAL,
        c1_look.look,
    );
    pt_check(
        &mut failures,
        "TC2",
        r3.probe == "gone" && r3.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "Manuscript chosen from the control must load P's page in full in it: R3 must \
                 find the probe gone and the body in Manuscript's face alone; R3 is {r3:?}, \
                 whose face names {:?}",
                r3.themes()
            )
        },
    );
    shows(&mut failures, "TC2", 3, TC_OCR_MANUSCRIPT, c1_look.look);
    shows(&mut failures, "TC4", 4, TC_OCR_MANUSCRIPT, c0_look.look);
    shows(&mut failures, "TC5", 5, TC_OCR_MANUSCRIPT, c1_look.look);
    pt_check(
        &mut failures,
        "TC5",
        r4.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "P in place must keep its theme, Manuscript; R4 is {r4:?}, whose face names {:?}",
                r4.themes()
            )
        },
    );
    shows(&mut failures, "TC6", 6, TC_OCR_MODERN, c1_look.look);
    shows(&mut failures, "TC6", 7, TC_OCR_MANUSCRIPT, c1_look.look);
    shows(&mut failures, "TC6", 8, TC_OCR_MODERN, c1_look.look);

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.fr.path.display(),
        failures.join("\n")
    );
}

// --- The control as it is built -------------------------------------------------------------

/// The scenario TD runs in its cage: this binary, on its payload alone.
const TD_SCENARIO: &str = r#"set -eu
exec "$TD_BIN" --exact preview_theme::preview_theme_dropdown_payload --ignored --nocapture --test-threads=1
"#;

/// The variable naming the file the payload writes its lines to; unset, the payload does nothing.
const TD_OUT_ENV: &str = "WOLF_TD_OUT";

/// The payload's output file in the cage's runtime directory.
const TD_OUT_NAME: &str = "wolf_gnome_td_control.txt";

/// The control's tooltip, as `specs/window-toolbar.md` words it.
const TD_TOOLTIP: &str = "Preview theme";

/// How many times the payload runs the main context, a [`TD_SPIN`] apart, before it gives up on
/// a widget being mapped.
const TD_SPINS: usize = 500;

/// How many times the payload runs the main context after a set, a [`TD_SPIN`] apart.
const TD_SETTLE_SPINS: usize = 20;

/// The pause between two runs of the payload's main context.
const TD_SPIN: Duration = Duration::from_millis(10);

/// Runs the default main context until `done` holds, for at most `spins` turns; whether it
/// holds then.
fn td_spin_until(spins: usize, done: impl Fn() -> bool) -> bool {
    let context = glib::MainContext::default();
    for _ in 0..spins {
        if done() {
            return true;
        }
        while context.iteration(false) {}
        std::thread::sleep(TD_SPIN);
    }
    done()
}

/// The marks of the open list's rows: each row's title and the opacity of its check icon, in
/// the order of a depth-first walk from `widget`.
fn td_marks(widget: &gtk::Widget, marks: &mut Vec<(String, f64)>) {
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(image) = c.downcast_ref::<gtk::Image>() {
            let title = c
                .prev_sibling()
                .and_downcast::<gtk::Label>()
                .map(|label| label.text().to_string());
            if let (Some(title), Some("object-select-symbolic")) =
                (title, image.icon_name().as_deref())
            {
                marks.push((title, c.opacity()));
            }
        }
        td_marks(&c, marks);
        child = c.next_sibling();
    }
}

/// The first list view under `widget`, depth first: the control's popup list.
fn td_list(widget: &gtk::Widget) -> Option<gtk::ListView> {
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(list) = c.downcast_ref::<gtk::ListView>() {
            return Some(list.clone());
        }
        if let Some(list) = td_list(&c) {
            return Some(list);
        }
        child = c.next_sibling();
    }
    None
}

/// Chooses row `position` of the popup list `list` as a click on the row does: the row is
/// selected, then activated.
fn td_choose(list: &gtk::ListView, position: u32, payload: &str) {
    for (action, args) in [
        ("list.select-item", (position, false, false).to_variant()),
        ("list.activate-item", position.to_variant()),
    ] {
        list.activate_action(action, Some(&args))
            .unwrap_or_else(|e| panic!("{payload}: {action} on the control's list failed: {e}"));
    }
}

/// The payload TD runs inside its cage: builds the control as the window does over core's
/// themes, shows it in a window of its own, and writes to `WOLF_TD_OUT` one tab-separated line
/// per reading: its tooltip; its list; for each set, the position it shows, whether it is
/// sensitive, how many items it lists and its natural width; whether its button is focusable;
/// with its list open, each row's title and check icon's opacity; and the themes its choices
/// ran, once it has chosen from the list Manuscript, the theme shown, then Traditional.
///
/// It returns at once when `WOLF_TD_OUT` is unset, so a run of the ignored tests outside TD's
/// cage passes it.
#[test]
#[ignore = "TD's payload, run inside its cage by its driver"]
fn preview_theme_dropdown_payload() {
    const PAYLOAD: &str = "preview_theme::preview_theme_dropdown_payload";
    let Some(out) = std::env::var_os(TD_OUT_ENV) else {
        return;
    };
    adw::init().unwrap_or_else(|e| panic!("{PAYLOAD}: libadwaita did not initialise: {e}"));
    let themes = wolf_core::PaneLayout::default().themes();
    let control = PreviewThemeDropDown::build(themes);
    let dropdown = control
        .widget()
        .downcast::<gtk::DropDown>()
        .unwrap_or_else(|w| panic!("{PAYLOAD}: the control is a {}, not a dropdown", w.type_()));
    let chosen: Rc<RefCell<Vec<PreviewTheme>>> = Rc::default();
    {
        let chosen = Rc::clone(&chosen);
        control.connect_choose(move |theme| chosen.borrow_mut().push(theme));
    }
    let window = gtk::Window::new();
    window.set_child(Some(&dropdown));
    window.present();
    assert!(
        td_spin_until(TD_SPINS, || dropdown.is_mapped()),
        "{PAYLOAD}: the control was never mapped in its window"
    );

    let mut lines = String::new();
    let tooltip = dropdown
        .tooltip_text()
        .map(|t| t.to_string())
        .unwrap_or_default();
    lines.push_str(&format!("tooltip\t{tooltip}\n"));
    let titles = |dropdown: &gtk::DropDown| -> Vec<String> {
        dropdown.model().map_or_else(Vec::new, |model| {
            (0..model.n_items())
                .filter_map(|i| model.item(i).and_downcast::<gtk::StringObject>())
                .map(|item| item.string().to_string())
                .collect()
        })
    };
    lines.push_str(&format!("list\t{}\n", titles(&dropdown).join(",")));
    let two: &'static [PreviewTheme] = &[PreviewTheme::Traditional, PreviewTheme::Modern];
    let sets = [
        ("modern-enabled", themes, Some(PreviewTheme::Modern), true),
        (
            "manuscript-disabled",
            themes,
            Some(PreviewTheme::Manuscript),
            false,
        ),
        (
            "traditional-enabled",
            themes,
            Some(PreviewTheme::Traditional),
            true,
        ),
        ("two-themes", two, Some(PreviewTheme::Modern), true),
        (
            "manuscript-again",
            themes,
            Some(PreviewTheme::Manuscript),
            true,
        ),
    ];
    for (name, list, pane, page) in sets {
        control.show(&preview_theme_ui::state(list, pane, None, page));
        td_spin_until(TD_SETTLE_SPINS, || false);
        let width = dropdown.measure(gtk::Orientation::Horizontal, -1).1;
        lines.push_str(&format!(
            "set\t{name}\t{}\t{}\t{}\t{width}\n",
            dropdown.selected(),
            dropdown.is_sensitive(),
            titles(&dropdown).len()
        ));
    }
    let mut child = dropdown.first_child();
    while let Some(c) = child {
        if c.is::<gtk::ToggleButton>() {
            lines.push_str(&format!("button\t{}\n", c.is_focusable()));
        }
        child = c.next_sibling();
    }
    dropdown.emit_by_name::<()>("activate", &[]);
    let popover = || {
        let mut child = dropdown.first_child();
        while let Some(c) = child {
            if c.is::<gtk::Popover>() {
                return Some(c);
            }
            child = c.next_sibling();
        }
        None
    };
    assert!(
        td_spin_until(TD_SPINS, || popover().is_some_and(|p| p.is_mapped())),
        "{PAYLOAD}: the control's list never opened"
    );
    let mut marks = Vec::new();
    if let Some(popover) = popover() {
        td_marks(&popover, &mut marks);
    }
    for (title, opacity) in marks {
        lines.push_str(&format!("mark\t{title}\t{opacity}\n"));
    }
    let list = td_list(dropdown.upcast_ref())
        .unwrap_or_else(|| panic!("{PAYLOAD}: the control's popup holds no list view"));
    for theme in [PreviewTheme::Manuscript, PreviewTheme::Traditional] {
        let position = themes
            .iter()
            .position(|listed| *listed == theme)
            .and_then(|index| u32::try_from(index).ok())
            .unwrap_or_else(|| panic!("{PAYLOAD}: core's themes {themes:?} lack {theme:?}"));
        td_choose(&list, position, PAYLOAD);
        td_spin_until(TD_SETTLE_SPINS, || false);
    }
    let ran: Vec<&str> = chosen.borrow().iter().map(|theme| theme.name()).collect();
    lines.push_str(&format!("chosen\t{}\n", ran.join(",")));
    std::fs::write(&out, lines).unwrap_or_else(|e| {
        panic!(
            "{PAYLOAD}: failed to write {}: {e}",
            Path::new(&out).display()
        )
    });
}

/// **TD. The control carries the spec's tooltip and core's themes by title; a set shows its
/// theme and its sensitivity and runs no choice, while each choice from its list runs one, of
/// the theme it shows too; it is as wide whichever theme it shows; its button takes no focus;
/// and its open list marks the theme it shows and no other**
/// (`specs/window-toolbar.md#the-preview-theme-control`).
///
/// It runs [`preview_theme_dropdown_payload`] in a cage, which builds the control as the window
/// does, shows it in a window of its own, sets it through `PreviewThemeDropDown::show`, opens
/// the list through the dropdown's `activate` signal, and chooses from it Manuscript, the theme
/// shown, then Traditional, each by the list's `list.select-item` and `list.activate-item`
/// actions, as a click on a row runs them.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the cage exits 0 and the payload wrote its lines | precondition |
/// | TD1 | the tooltip is [`TD_TOOLTIP`] | behaviour |
/// | TD2 | the list is core's themes' titles, in order | behaviour |
/// | TD3 | each set shows its theme's position and its sensitivity, and the two-theme set lists two | behaviour |
/// | TD4 | no set ran a choice, and the choices from the list ran one each, of Manuscript, the theme shown, then of Traditional | behaviour |
/// | TD5 | the natural width is the same for each of core's themes shown | behaviour |
/// | TD6 | the dropdown's button is not focusable | behaviour |
/// | TD7 | with the list open, the row of the theme shown, Manuscript, and no other has its check icon opaque | behaviour |
///
/// ## Premises
///
/// A probe of the pinned GTK under `cage` measured that a click on a row of the list and Return
/// in it raise the list's `activate` for the row shown too, as its `list.select-item` and
/// `list.activate-item` actions do, open or closed, and that a set of the dropdown raises none.
#[test]
fn theme_control_is_set_without_a_choice_and_keeps_its_width_under_cage() {
    const SMOKE: &str = "theme_control_is_set_without_a_choice_and_keeps_its_width_under_cage";
    let runtime_dir = require_smoke_env();
    let out = runtime_dir.join(TD_OUT_NAME);
    clear_evidence(&out, SMOKE);
    let exe = std::env::current_exe()
        .unwrap_or_else(|e| panic!("{SMOKE}: this test binary's own path is unknown: {e}"));

    let status = cage_command(TD_SCENARIO, &make_temp_cwd(), &runtime_dir)
        .env("TD_BIN", &exe)
        .env(TD_OUT_ENV, &out)
        .status()
        .unwrap_or_else(|e| panic!("{SMOKE}: failed to spawn `cage` for the payload: {e}"));
    assert!(
        status.success(),
        "{SMOKE}: the cage running the payload exited {status}. A 101 is the payload panicking, \
         and its message in the cage log names libadwaita's init, the control's map or its list; \
         any other code is the cage, its bus or the scenario failing around the payload."
    );
    assert!(
        out.exists(),
        "{SMOKE}: the cage exited 0 but the payload wrote nothing to {}: its `--exact` name \
         matched no test, so no control was built.",
        out.display()
    );
    let text = read_readback(&out, SMOKE);
    eprintln!("{SMOKE} readings: the payload wrote:\n{text}");
    let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
    let field = |key: &str| -> Vec<Vec<&str>> {
        rows.iter()
            .filter(|row| row.first() == Some(&key))
            .map(|row| row[1..].to_vec())
            .collect()
    };

    assert_eq!(
        field("tooltip"),
        [vec![TD_TOOLTIP]],
        "{SMOKE}: TD1: the control's tooltip must read {TD_TOOLTIP:?}, the spec's"
    );
    assert_eq!(
        field("list"),
        [vec!["Traditional,Modern,Manuscript"]],
        "{SMOKE}: TD2: the control must list core's themes by title, in core's order"
    );
    let sets = field("set");
    let want = [
        ["modern-enabled", "1", "true", "3"],
        ["manuscript-disabled", "2", "false", "3"],
        ["traditional-enabled", "0", "true", "3"],
        ["two-themes", "1", "true", "2"],
        ["manuscript-again", "2", "true", "3"],
    ];
    let got: Vec<Vec<&str>> = sets.iter().map(|set| set[..4].to_vec()).collect();
    assert_eq!(
        got, want,
        "{SMOKE}: TD3: each set must show its theme's position in the list it sets, with its \
         sensitivity, and list that list's themes; left is (set, position, sensitive, items)"
    );
    assert_eq!(
        field("chosen"),
        [vec!["manuscript,traditional"]],
        "{SMOKE}: TD4: no set may run a choice, and each choice from the list must run one, of \
         Manuscript, the theme shown, then of Traditional. A theme for each set that changed \
         the position means a set ran Set Theme; Traditional alone means a choice of the theme \
         shown runs nothing; none at all means a person's choice runs nothing"
    );
    let widths: Vec<&str> = sets
        .iter()
        .filter(|set| set[3] == "3")
        .map(|set| set[4])
        .collect();
    assert!(
        widths.iter().all(|w| *w == widths[0]) && widths[0] != "0",
        "{SMOKE}: TD5: the control's natural width must be the same whichever of core's themes \
         it shows; it is {widths:?} across the sets {sets:?}"
    );
    assert_eq!(
        field("button"),
        [vec!["false"]],
        "{SMOKE}: TD6: the dropdown's button must not be focusable, or GTK gives it the keys \
         after a choice and after Escape"
    );
    let marks = field("mark");
    let opaque: Vec<&str> = marks
        .iter()
        .filter(|mark| mark[1] != "0")
        .map(|mark| mark[0])
        .collect();
    assert!(
        marks.len() == 3 && opaque == ["Manuscript"],
        "{SMOKE}: TD7: with the list open, the row of the theme shown, Manuscript, and no other \
         must have its check icon opaque; the rows' marks are {marks:?}. No marks at all means \
         the list draws its rows through the button's factory"
    );
}

/// The reading of the edit-in-place smokes' header-bar control: the text of its band in the
/// capture at `png`, lowercased, its crop at `band_png`.
fn tc_text(png: &Path, band_png: &Path, smoke: &str) -> String {
    ocr_band_to_lowercase(png, tc_band(), band_png, smoke)
}

// --- An edit-in-place pane's theme -----------------------------------------------------------

/// The Markdown buffer the edit-in-place scenarios edit in place. Its name carries no asserted
/// term.
pub(crate) const EIT_FILE: &str = "eitdoc.md";

/// The line the search starts on, the first of the three paragraphs that hold `quagga`.
const EIT_SEARCH_LINE: u32 = 123;

/// The unit of [`EIT_SEARCH_LINE`]'s paragraph, and its first row.
const EIT_SEARCH_UNIT: &str = "123-124";
const EIT_SEARCH_ROW: &str = "The quagga.";

/// The heading's unit, where the cursor starts, and its row.
const EIT_HEADING_UNIT: &str = "1-2";
const EIT_HEADING: &str = "# Theme probe";

/// What `/quagga` from [`EIT_SEARCH_LINE`] paints outside [`EIT_SEARCH_UNIT`], as (unit, text).
const EIT_PAINTED: [(&str, &str); 2] = [("125-126", "quagga"), ("127-127", "quagga")];

/// The characters GT1 types before `quagga` on [`EIT_SEARCH_LINE`], one at a time.
const EIT_TYPED: &str = "vwxyz";

/// Each theme's body face, which its sheet names first in the body's `font-family`.
const EIT_FACES: [(PreviewTheme, &str); 3] = [
    (PreviewTheme::Traditional, "Source Serif 4"),
    (PreviewTheme::Modern, "Source Sans 3"),
    (PreviewTheme::Manuscript, "iA Writer Mono S"),
];

/// Typed into the palette by GT2 to reach the Preview Theme: Manuscript row: a subsequence of its
/// title and of no other, which [`assert_palette_queries_are_unique`] checks before launch.
const EIT_PALETTE_QUERY: &str = "manuscript";

/// The start of the line GT3 writes to the cage log with the count of the app's web processes it
/// stops.
const EIT_PROCESSES_PREFIX: &str = "eit-web-processes:";

/// The text of [`EIT_FILE`], ending in a newline: a heading, sixty one-line filler paragraphs,
/// then three paragraphs that each hold `quagga` once, the first on [`EIT_SEARCH_LINE`], each
/// paragraph followed by a blank line but the last.
fn eit_body() -> String {
    let mut body = format!("{EIT_HEADING}\n\n");
    for k in 1..=60 {
        body.push_str(&format!("Filler paragraph {k:02}.\n\n"));
    }
    body.push_str(&format!("{EIT_SEARCH_ROW}\n\nA quagga.\n\nLast quagga.\n"));
    body
}

/// Panics as a premise of `smoke` unless [`eit_body`]'s units open with [`EIT_HEADING_UNIT`] and
/// end with [`EIT_SEARCH_UNIT`] and the two units of [`EIT_PAINTED`], and writes it into `cwd`.
fn write_eit_doc(smoke: &str, cwd: &Path) {
    let body = eit_body();
    let units: Vec<String> = unit_table(&body)
        .iter()
        .map(|unit| format!("{}-{}", unit.first_line, unit.last_line))
        .collect();
    let tail: Vec<&str> = units
        .iter()
        .rev()
        .take(3)
        .rev()
        .map(String::as_str)
        .collect();
    assert!(
        units.first().map(String::as_str) == Some(EIT_HEADING_UNIT)
            && tail == [EIT_SEARCH_UNIT, EIT_PAINTED[0].0, EIT_PAINTED[1].0],
        "{smoke}: premise: {EIT_FILE}'s units must open with {EIT_HEADING_UNIT} and end with the \
         units the assertions name; they open with {:?} and end with {tail:?}",
        units.first()
    );
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(smoke, cwd, &[(EIT_FILE, body.trim_end_matches('\n'))]);
}

/// The page script of the reading `@LABEL@`, which answers as one JSON string whether the page
/// holds `window.__wolfThemeProbe`, `kept` or `gone`, the body's computed `fontFamily`, and the
/// registry of the `wolf-search` highlight, each range as its unit `F-L`, `?` when its start lies
/// in no tagged element, and its text, sorted. With `@SET@` true it sets the probe after reading
/// it. A navigation gives the page a new `window`, so a probe that is gone shows a full load.
const EIT_SCRIPT_TEMPLATE: &str = r#"(function () {
  var probe = window.__wolfThemeProbe === undefined ? 'gone' : 'kept';
  if (@SET@) { window.__wolfThemeProbe = 1; }
  var h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-search') : undefined;
  var unitOf = function (r) {
    var n = r.startContainer;
    var e = n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement;
    var tagged = e ? e.closest('[data-wolf-unit]') : null;
    var u = tagged ? /^(\d+-\d+) /.exec(tagged.getAttribute('data-wolf-unit')) : null;
    return u ? u[1] : '?';
  };
  var reader = document.createRange();
  var textOf = function (r) {
    reader.setStart(r.startContainer, r.startOffset);
    reader.setEnd(r.endContainer, r.endOffset);
    return reader.toString();
  };
  var registry = h ? Array.from(h, function (r) { return [unitOf(r), textOf(r)]; }).sort() : [];
  return JSON.stringify({ label: '@LABEL@', target: null, reading: { probe: probe,
    face: getComputedStyle(document.body).fontFamily, registry: registry } });
})()"#;

/// One [`EIT_SCRIPT_TEMPLATE`] answer: the probe, `kept` or `gone`, the body's `fontFamily`, and
/// the registry as (unit, text) pairs.
#[derive(Debug)]
struct EitReading {
    probe: String,
    face: String,
    registry: Vec<(String, String)>,
}

impl EitReading {
    /// Parses an answer's raw JSON; `None` when it holds no such reading.
    fn parse(raw: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(raw).ok()?;
        let reading = &value["reading"];
        let string = |v: &Value| v.as_str().map(str::to_owned);
        let registry = reading["registry"]
            .as_array()?
            .iter()
            .map(|range| Some((string(&range[0])?, string(&range[1])?)))
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            probe: string(&reading["probe"])?,
            face: string(&reading["face"])?,
            registry,
        })
    }

    /// The themes whose body face the reading's `fontFamily` names.
    fn themes(&self) -> Vec<PreviewTheme> {
        EIT_FACES
            .iter()
            .filter(|(_, face)| self.face.contains(face))
            .map(|&(theme, _)| theme)
            .collect()
    }
}

/// [`EIT_PAINTED`] as owned pairs, for comparing with a registry.
fn eit_painted() -> Vec<(String, String)> {
    EIT_PAINTED
        .iter()
        .map(|&(unit, text)| (unit.to_owned(), text.to_owned()))
        .collect()
}

/// Writes one [`EIT_SCRIPT_TEMPLATE`] script under `runtime_dir` for each of `readings`, a label
/// and whether it sets the probe, named after `tag` and the label, and sets each on `cmd` as
/// `EIT_<label>`, with the environment the page-script action and the active-range log need.
fn eit_env(
    smoke: &str,
    tag: &str,
    cmd: &mut Command,
    runtime_dir: &Path,
    readings: &[(&str, bool)],
) {
    for &(label, set) in readings {
        let path = runtime_dir.join(format!("wolf_gnome_eit_{tag}_{label}.js"));
        let script = EIT_SCRIPT_TEMPLATE
            .replace("@LABEL@", label)
            .replace("@SET@", if set { "true" } else { "false" });
        std::fs::write(&path, script).unwrap_or_else(|e| {
            panic!(
                "{smoke}: failed to write the script {}: {e}",
                path.display()
            )
        });
        cmd.env(format!("EIT_{label}"), path);
    }
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("EIT_DOC", EIT_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE);
}

/// Whether `status` is a code this file's scenarios' own legs exit with: [`THEME_EXITS`]'
/// readbacks and `page_script`'s [`GK_PAGE_SCRIPT_EXIT`].
fn eit_leg_exit(status: ExitStatus) -> bool {
    status
        .code()
        .is_some_and(|code| THEME_EXITS.contains(&code) || code == GK_PAGE_SCRIPT_EXIT)
}

/// The reading labelled `label` in `log`, which must have run in window `win`'s page. Panics as a
/// precondition otherwise, or when it holds no [`EitReading`].
fn eit_answer(smoke: &str, log: &SlLog, label: &str, win: i64, whose: &str) -> EitReading {
    let answer = log.answer(smoke, label);
    assert_eq!(
        answer.win, win,
        "{smoke}: premise: {label} must run in {whose}'s page, window {win}, the active pane's; \
         it ran in window {}",
        answer.win
    );
    EitReading::parse(&answer.raw).unwrap_or_else(|| {
        panic!(
            "{smoke}: precondition: {label} must answer its probe, face and registry; it \
             answered {}",
            answer.raw
        )
    })
}

/// The first Neovim window handle of readback `path`.
fn eit_win(path: &Path, smoke: &str) -> i64 {
    read_ints(path, 1, smoke)[0]
}

/// Window `win`'s last active-range line before marker `k` and after marker `k - 1`, described,
/// `none` when there is none.
fn eit_last(log: &SlLog, win: i64, k: usize) -> (Option<&FrLine>, String) {
    let line = log.fr.segment(win, k).into_iter().last();
    let text = line.map_or_else(|| "none".to_owned(), FrLine::text);
    (line, text)
}

/// What GT1's exit codes mean, for failure messages.
const EIT_A_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line. 29: Neovim did not answer readback G0, after the split and the probe \
     clicks. 30: Neovim did not answer readback W, after Manuscript was chosen.";

/// GT1's readings, in order, and whether each sets the probe.
const EIT_A_READINGS: [(&str, bool); 5] = [
    ("R1", true),
    ("R2", true),
    ("R3", false),
    ("R4", false),
    ("R5", false),
];

/// The markers [`EIT_A_BODY`] writes to stderr, in order; each splits the cage log.
const EIT_A_MARKERS: [&str; 10] = [
    "EIT_A_M1_SEARCHED",
    "EIT_A_M2_MANUSCRIPT",
    "EIT_A_T1",
    "EIT_A_T2",
    "EIT_A_T3",
    "EIT_A_T4",
    "EIT_A_T5",
    "EIT_A_M3_TYPED",
    "EIT_A_M4_PREVIEW",
    "EIT_A_M5_EDIT_IN_PLACE",
];

/// Body of [`a_theme_chosen_for_an_edit_in_place_pane_loads_its_page_in_full_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`PD_HELPERS`], [`EXTRAS_HELPERS`], [`FR_HELPERS`],
/// [`SL_HELPERS`] and [`TC_HELPERS`].
///
/// It opens [`EIT_FILE`], splits it into L and R with `pd_split` and clicks L; G0. It runs
/// `:WolfEditInPlace` on L. The cursor goes to [`EIT_SEARCH_LINE`] and `/quagga` is searched;
/// R1, M1. `tc_choose_last` chooses Manuscript from the header bar's control; W, R2, M2. `i`,
/// then each of [`EIT_TYPED`] after a settle, a marker after each; Escape, R3, M3. `:WolfPreview`,
/// R4, M4; `:WolfEditInPlace`, R5, M5.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and 40
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `16` | a reading | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
/// | `29` | G0 | Neovim did not answer after the split and the probe clicks |
/// | `30` | W | Neovim did not answer after Manuscript's load |
const EIT_A_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome theme smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $EIT_DOC"
pd_split
click_at "$L_X" "$PROBE_Y"
pd_layout "$G0" 29 ' %d %d' ', g:pdl, g:pdr'
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"

# --- the search below the first screen, in Traditional --------------------------------------
nvim_ex "call cursor($EIT_LINE, 1)"
sleep "$MOVE_SETTLE"
wtype -- /quagga
wtype -k Return
sleep "$MOVE_SETTLE"
page_script "$EIT_R1"
echo EIT_A_M1_SEARCHED >&2

# --- Manuscript chosen from the header bar's control ----------------------------------------
tc_choose_last
read_back "$EIT_W" "[winwidth(g:pdl), winheight(g:pdl)]" 30
page_script "$EIT_R2"
echo EIT_A_M2_MANUSCRIPT >&2

# --- typing, one character at a time -----------------------------------------------------
wtype -- i
sleep "$MOVE_SETTLE"
n=0
for c in $(echo "$EIT_TYPED" | sed 's/./& /g'); do
    n=$((n + 1))
    wtype -- "$c"
    sleep "$EDIT_SETTLE"
    echo "EIT_A_T$n" >&2
done
wtype -k Escape
sleep "$MOVE_SETTLE"
page_script "$EIT_R3"
echo EIT_A_M3_TYPED >&2

# --- a preview and back ------------------------------------------------------------------
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
page_script "$EIT_R4"
echo EIT_A_M4_PREVIEW >&2
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
page_script "$EIT_R5"
echo EIT_A_M5_EDIT_IN_PLACE >&2
grim "$OUT_PNG"

hsend quit
exit 0
"#;

/// GT1: **the theme chosen from the header bar's control for a pane that edits in place loads
/// its page in full in that theme, after which the page stands as after any full load; typing
/// then takes no full load, and the pane keeps its theme as a preview and back**
/// (`specs/preview.md#edit-in-place-pages`, `specs/preview.md#loading-a-page`,
/// `specs/edit-in-place.md#presenting-frames`, `specs/edit-in-place.md#the-panes-grid`,
/// `specs/page-search.md#search-matches`).
///
/// ## The scenario
///
/// One launch through [`pointer_command`], with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`EIT_A_BODY`] walks L, which edits in place on [`EIT_FILE`]
/// beside R, a plain editor of it, through the theme's load, the page answering
/// [`EIT_A_READINGS`] in turn and [`EIT_A_MARKERS`] splitting the cage log. G0 reads the layout
/// before Edit in Place, since the grid of a pane that shows its page is in the page's cells. W
/// reads `[winwidth(g:pdl), winheight(g:pdl)]`. "The last line before M" is L's last
/// active-range line between the marker before M and M.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test
/// fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; G0 holds two distinct windows side by side; every point is inside the extents; the markers are in order; each reading has one answer from L's window | precondition |
/// | — | R1's face is Traditional's and its registry [`EIT_PAINTED`]; the last line before M1 presents [`EIT_SEARCH_UNIT`], in a cell whose height differs from the editor's | premise |
/// | EA3 | R2's probe is gone and its face is Manuscript's alone | behaviour |
/// | EA4 | the last line before M2 answers the editor's cell height | behaviour |
/// | EA5 | W is the last line before M2's `[cell.columns, cell.rows]` | behaviour |
/// | EA6 | the last line before M2 presents [`EIT_SEARCH_UNIT`] with its rows | behaviour |
/// | EA7 | R2's registry is [`EIT_PAINTED`] | behaviour |
/// | EA8 | the last line before M2 has the slot's first row, the cursor's, inside the viewport | behaviour |
/// | EA9 | the last line before each typed character's marker presents the row holding it | behaviour |
/// | EA10 | R3's probe is kept: the typing took no full load | behaviour |
/// | EA11 | R4's face, the preview's, is Manuscript's alone | behaviour |
/// | EA12 | R5's face is Manuscript's alone, and a line between M4 and M5 is a present | behaviour |
///
/// ## Premises
///
/// TC's premises about the control's list hold here, so `tc_choose_last` chooses Manuscript,
/// the last of core's themes.
///
/// The editor's cell height is [`cell_metrics_for_smoke`]'s, which a Manuscript page takes on its
/// root, and Traditional's is `base.css`'s 24 px `--wolf-baseline`, which the premise row checks
/// differs from it.
#[test]
fn a_theme_chosen_for_an_edit_in_place_pane_loads_its_page_in_full_under_cage() {
    const SMOKE: &str =
        "a_theme_chosen_for_an_edit_in_place_pane_loads_its_page_in_full_under_cage";

    let themes = wolf_core::PaneLayout::default().themes();
    assert_eq!(
        themes.last(),
        Some(&PreviewTheme::Manuscript),
        "{SMOKE}: premise: Manuscript must be the last of core's themes {themes:?}, the row End \
         reaches in the control's list"
    );
    let cell_h = cell_metrics_for_smoke().cell_h;
    let model = DragModel::at_launch();
    model.assert_zones(SMOKE);
    let points = Points::of(&model);
    let (tc_x, tc_y) = tc_click_point();

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_eit_doc(SMOKE, &cwd);
    let g0_path = runtime_dir.join("wolf_gnome_eit_a_g0.txt");
    let w_path = runtime_dir.join("wolf_gnome_eit_a_w.txt");
    let out_png = runtime_dir.join("wolf_gnome_eit_a_last.png");
    for path in [&g0_path, &w_path, &out_png] {
        clear_evidence(path, SMOKE);
    }

    let body = format!(
        "{PD_HELPERS}\n{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{TC_HELPERS}\n{EIT_A_BODY}"
    );
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    points.env(&mut cmd);
    eit_env(SMOKE, "a", &mut cmd, &runtime_dir, &EIT_A_READINGS);
    cmd.env("TC_X", tc_x.to_string())
        .env("TC_Y", tc_y.to_string())
        .env("EIT_LINE", EIT_SEARCH_LINE.to_string())
        .env("EIT_TYPED", EIT_TYPED)
        .env("G0", &g0_path)
        .env("EIT_W", &w_path);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place theme scenario");
    if !eit_leg_exit(status) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }
    let extents = read_output_extents(&cwd, SMOKE);

    // --- Preconditions --------------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&g0_path, &w_path, &out_png],
        codes: EIT_A_CODES,
    };
    evidence.require(&[&g0_path], "G0");
    let (g0, ids) = require(
        read_layout(&g0_path, 2, SMOKE),
        SMOKE,
        status,
        "G0",
        EIT_A_CODES,
    );
    assert_side_by_side(SMOKE, "G0", &g0, &ids);
    points.assert_inside(SMOKE, extents);
    assert_inside_extents(SMOKE, "the control's centre", (tc_x, tc_y), extents);
    let l_win = ids[0];
    println!("{SMOKE} readings: G0 {g0:?}; the editor's cell height {cell_h}");
    let mut failures = Vec::new();

    // --- The theme's legs, collected ------------------------------------------------------
    evidence.require(&[&g0_path, &w_path, &out_png], "EA3 to EA12");
    let grid = read_ints(&w_path, 2, SMOKE);
    let log = SlLog::read(SMOKE, &runtime_dir, &EIT_A_MARKERS);
    log.print(SMOKE);
    let [r1, r2, r3, r4, r5] =
        EIT_A_READINGS.map(|(label, _)| eit_answer(SMOKE, &log, label, l_win, "L"));
    println!("{SMOKE} readings: W {grid:?}; R1 {r1:?}; R2 {r2:?}; R3 {r3:?}; R4 {r4:?}; R5 {r5:?}");
    let (searched, searched_text) = eit_last(&log, l_win, 1);
    let traditional_h = searched.and_then(|line| line.cell("height"));
    pt_check(
        &mut failures,
        "premise",
        r1.themes() == [PreviewTheme::Traditional]
            && r1.registry == eit_painted()
            && searched.is_some_and(|line| line.presents(EIT_SEARCH_UNIT, &[EIT_SEARCH_ROW, ""]))
            && traditional_h.is_some_and(|h| !near(h, cell_h)),
        || {
            format!(
                "premise: before the theme's choice R1 must read Traditional's face and the \
                 registry {EIT_PAINTED:?}, and the last line before M1 present {EIT_SEARCH_UNIT} \
                 in a cell whose height differs from the editor's {cell_h} px, or Manuscript's \
                 cell cannot be told from Traditional's; R1 is {r1:?}, the line {searched_text}"
            )
        },
    );
    pt_check(
        &mut failures,
        "EA3",
        r2.probe == "gone" && r2.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "after Manuscript was chosen from the header bar's control, R2 must find the \
                 probe gone, a new document, and the body in Manuscript's face alone; R2 is \
                 {r2:?}, whose face names {:?}. Traditional's face means the page ignored its \
                 pane's theme, or the control ran no Set Theme",
                r2.themes()
            )
        },
    );
    let (manuscript, manuscript_text) = eit_last(&log, l_win, 2);
    pt_check(
        &mut failures,
        "EA4",
        manuscript
            .and_then(|line| line.cell("height"))
            .is_some_and(|h| near(h, cell_h)),
        || {
            format!(
                "in Manuscript the page's cell must be the editor's, {cell_h} px tall, where \
                 Traditional's was {traditional_h:?}; the last line before M2 is \
                 {manuscript_text}"
            )
        },
    );
    pt_check(
        &mut failures,
        "EA5",
        manuscript
            .and_then(FrLine::grid)
            .is_some_and(|page| page.as_slice() == grid.as_slice()),
        || {
            format!(
                "in Manuscript Neovim's [winwidth, winheight] for L, {grid:?}, must be the page's \
                 [cell.columns, cell.rows]; the last line before M2 is {manuscript_text}"
            )
        },
    );
    pt_check(
        &mut failures,
        "EA6",
        manuscript.is_some_and(|line| line.presents(EIT_SEARCH_UNIT, &[EIT_SEARCH_ROW, ""])),
        || {
            format!(
                "after the full load in Manuscript the page must present {EIT_SEARCH_UNIT} with \
                 its rows in a slot of their height; the last line before M2 is \
                 {manuscript_text}"
            )
        },
    );
    pt_check(&mut failures, "EA7", r2.registry == eit_painted(), || {
        format!(
            "after the full load in Manuscript the page must paint the matches outside \
             {EIT_SEARCH_UNIT} again, {EIT_PAINTED:?}; R2's registry is {:?}",
            r2.registry
        )
    });
    let in_view = manuscript.and_then(|line| {
        let top = line.slot("top")? - line.number("scroll")?;
        let bottom = top + line.cell("height")?;
        Some((top, bottom, line.number("viewport")?))
    });
    pt_check(
        &mut failures,
        "EA8",
        in_view.is_some_and(|(top, bottom, viewport)| {
            top >= -FR_TOLERANCE_PX && bottom <= viewport + FR_TOLERANCE_PX
        }),
        || {
            format!(
                "after the full load in Manuscript the cursor's row, the slot's first, must lie \
                 in the viewport; (its top, its bottom, the viewport's height) is {in_view:?} and \
                 the last line before M2 {manuscript_text}"
            )
        },
    );
    for k in 1..=EIT_TYPED.len() {
        let row = format!("The {}{}", &EIT_TYPED[..k], &EIT_SEARCH_ROW[4..]);
        let (typed, typed_text) = eit_last(&log, l_win, 2 + k);
        pt_check(
            &mut failures,
            "EA9",
            typed.is_some_and(|line| line.presents(EIT_SEARCH_UNIT, &[row.as_str(), ""])),
            || {
                format!(
                    "in Manuscript, character {k} typed must be presented in the slot's row as \
                     {row:?}; the last line before its marker is {typed_text}"
                )
            },
        );
    }
    pt_check(&mut failures, "EA10", r3.probe == "kept", || {
        format!(
            "typing in Manuscript must take no full load of the page, so R3 keeps the probe R2 \
             set; R3 is {r3:?}"
        )
    });
    pt_check(
        &mut failures,
        "EA11",
        r4.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "as a preview, L's page must stay in its pane's theme, Manuscript; R4 is {r4:?}, \
                 whose face names {:?}",
                r4.themes()
            )
        },
    );
    let presents_back = log
        .fr
        .segment(l_win, 10)
        .iter()
        .any(|line| line.call.ends_with("present") && line.slot("height").is_some());
    pt_check(
        &mut failures,
        "EA12",
        r5.themes() == [PreviewTheme::Manuscript] && presents_back,
        || {
            format!(
                "back in place, L's page must stay in Manuscript and be presented a frame; R5 is \
                 {r5:?}, whose face names {:?}, and a present between M4 and M5 is \
                 {presents_back}",
                r5.themes()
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

/// GT2's readback of P's window, under the cage's runtime directory. Its path is typed into the
/// command line.
pub(crate) const EIT_B_P_NAME: &str = "wolf_gnome_eit_b_p.txt";

/// GT2's readback of Q's window, as [`EIT_B_P_NAME`] is.
pub(crate) const EIT_B_Q_NAME: &str = "wolf_gnome_eit_b_q.txt";

/// GT2's readback of S's window, as [`EIT_B_P_NAME`] is.
pub(crate) const EIT_B_S_NAME: &str = "wolf_gnome_eit_b_s.txt";

/// GT2's readback of T's window, as [`EIT_B_P_NAME`] is.
pub(crate) const EIT_B_T_NAME: &str = "wolf_gnome_eit_b_t.txt";

/// What GT2's exit codes mean, for failure messages.
const EIT_B_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line. 29: Neovim did not answer readback P, after Edit in Place. 30: Neovim \
     did not answer readback Q, S or T, after a split.";

/// GT2's readings, in order, and whether each sets the probe.
const EIT_B_READINGS: [(&str, bool); 10] = [
    ("R1", true),
    ("R2", false),
    ("R3", false),
    ("R4", false),
    ("R5", true),
    ("R6", false),
    ("R7", false),
    ("R8", false),
    ("R9", false),
    ("R10", false),
];

/// The markers [`EIT_B_BODY`] writes to stderr, in order; each splits the cage log.
const EIT_B_MARKERS: [&str; 10] = [
    "EIT_B_M1_LOADED",
    "EIT_B_M2_MODERN",
    "EIT_B_M3_PALETTE",
    "EIT_B_M4_SPLIT",
    "EIT_B_M5_P",
    "EIT_B_M6_Q_MODERN",
    "EIT_B_M7_P_AGAIN",
    "EIT_B_M8_S",
    "EIT_B_M9_P_BACK",
    "EIT_B_M10_T",
];

/// Body of [`a_new_pane_takes_the_stored_default_and_a_command_sets_one_pane_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`], [`SL_HELPERS`] and
/// [`TC_HELPERS`].
///
/// It opens [`EIT_FILE`] in the lone pane P and runs `:WolfEditInPlace`; P, R1, M1. It types
/// `:WolfPreviewThemeModern`; R2, M2, C1. It runs Preview Theme: Manuscript from the palette,
/// queried as [`EIT_PALETTE_QUERY`]; R3, M3. `<C-w>v` makes Q; Q, R4, M4. `<C-w>w` goes to P;
/// R5, M5. `<C-w>w` goes back to Q and `:WolfPreviewThemeModern` is typed there; R6, M6.
/// `<C-w>w` goes to P; R7, M7. `<C-w>v` makes S of P; S, R8, M8. `<C-w>p` goes back to P; R9,
/// M9. `tc_choose_last` chooses Manuscript, the theme the header bar's control shows, and
/// `<C-w>v` makes T of P; T, R10, M10.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `16` | a reading | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
/// | `29` | P | Neovim did not answer after Edit in Place |
/// | `30` | Q, S, T | Neovim did not answer after a split |
const EIT_B_BODY: &str = r#"
# The page's full load in the chosen theme; see THEME_SETTLE in extras.rs.
THEME_SETTLE=4.0

if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome theme smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $EIT_DOC"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
read_back "$EIT_P" "[win_getid()]" 29
page_script "$EIT_R1"
echo EIT_B_M1_LOADED >&2

nvim_ex "WolfPreviewThemeModern"
sleep "$THEME_SETTLE"
page_script "$EIT_R2"
echo EIT_B_M2_MODERN >&2
grim "$C1_PNG"

wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$EIT_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$THEME_SETTLE"
page_script "$EIT_R3"
echo EIT_B_M3_PALETTE >&2

chord_w v
sleep "$FR_PAGE_SETTLE"
read_back "$EIT_Q" "[win_getid()]" 30
page_script "$EIT_R4"
echo EIT_B_M4_SPLIT >&2

chord_w w
sleep "$MOVE_SETTLE"
page_script "$EIT_R5"
echo EIT_B_M5_P >&2

chord_w w
sleep "$MOVE_SETTLE"
nvim_ex "WolfPreviewThemeModern"
sleep "$THEME_SETTLE"
page_script "$EIT_R6"
echo EIT_B_M6_Q_MODERN >&2

chord_w w
sleep "$MOVE_SETTLE"
page_script "$EIT_R7"
echo EIT_B_M7_P_AGAIN >&2

chord_w v
sleep "$FR_PAGE_SETTLE"
read_back "$EIT_S" "[win_getid()]" 30
page_script "$EIT_R8"
echo EIT_B_M8_S >&2

chord_w p
sleep "$MOVE_SETTLE"
page_script "$EIT_R9"
echo EIT_B_M9_P_BACK >&2

tc_choose_last
chord_w v
sleep "$FR_PAGE_SETTLE"
read_back "$EIT_T" "[win_getid()]" 30
page_script "$EIT_R10"
echo EIT_B_M10_T >&2

hsend quit
exit 0
"#;

/// GT2: **a Preview Theme command, typed or run from the palette, loads the page of the active
/// pane that edits in place in that theme and makes it the default, which a new pane that never
/// showed a page takes for its first; a command on one pane leaves the other's page alone; the
/// header bar's control follows a command; setting the control as the focus moves to a pane of
/// another theme sets no default; and choosing from it the theme it shows makes that theme the
/// default** (`specs/pane-model.md#preview-themes`, `specs/preview.md#loading-a-page`,
/// `specs/window-toolbar.md#the-preview-theme-control`).
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`EIT_B_BODY`] walks P, which edits in place on [`EIT_FILE`],
/// Q, the split `<C-w>v` makes of it, S, the split it makes of P next, and T, the split it makes
/// of P last, the page answering [`EIT_B_READINGS`] in turn. P, Q, S and T read
/// `[win_getid()]`. C1 is read by OCR of the header bar's control, in TC's band.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; the control's centre is inside the output; P, Q, S and T each name a window, and no two are the same; the markers are in order; R1, R2, R3, R5, R7 and R9 answer from P's window, R4 and R6 from Q's, R8 from S's and R10 from T's | precondition |
/// | — | R1's face is Traditional's alone; R9's is Manuscript's alone, the theme the control shows when it is chosen | premise |
/// | EB1 | R2's probe is gone and its face is Modern's alone | behaviour |
/// | EB2 | C1: the header bar's control reads Modern's name, and not Traditional's | behaviour |
/// | EB3 | R3's face is Manuscript's alone | behaviour |
/// | EB4 | R4's face, Q's first page's, is Manuscript's alone | behaviour |
/// | EB5 | R6's face, Q's after its command, is Modern's alone | behaviour |
/// | EB6 | R7's probe, which R5 set, is kept and its face is Manuscript's alone | behaviour |
/// | EB7 | R8's face, S's first page's, is Modern's alone: the default Q's command set | behaviour |
/// | EB8 | R10's face, T's first page's, is Manuscript's alone: the default the choice of the theme the control showed set | behaviour |
///
/// ## Premises
///
/// - A split of a pane that edits in place edits in place on the same file, as core's IT2 in
///   `crates/wolf-core/tests/in_place_theme.rs` asserts, so Q shows a page.
/// - The window `<C-w>v` makes is the current one, and the page-script action runs in the active
///   pane's page, so R4 reads Q's page; the precondition row checks every answer's window.
/// - [`EIT_PALETTE_QUERY`] is a subsequence of Preview Theme: Manuscript's title and of no other,
///   which [`assert_palette_queries_are_unique`] checks before launch, so Return runs that command.
/// - The `<C-w>w` to P before S's split changes the theme the control shows, from Q's Modern to
///   P's Manuscript, so a set of the control that ran Set Theme would make Manuscript the default
///   S takes, and EB7 tells it from one that ran none.
/// - `<C-w>p` from S, just made of P, goes back to P, as the pinned Neovim answers with the app's
///   `init.lua`, so R9 reads P's page. TC's premises about the list hold, so `tc_choose_last`
///   chooses the list's last row, Manuscript, which the control then shows.
/// - A split takes the default rather than its pane's theme, which EB7 shows, so EB8 tells a
///   choice of the theme shown that ran Set Theme from one that ran none.
#[test]
fn a_new_pane_takes_the_stored_default_and_a_command_sets_one_pane_under_cage() {
    const SMOKE: &str =
        "a_new_pane_takes_the_stored_default_and_a_command_sets_one_pane_under_cage";

    assert_palette_queries_are_unique(SMOKE, &[(EIT_PALETTE_QUERY, "preview_theme_manuscript")]);

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_eit_doc(SMOKE, &cwd);
    let p_path = runtime_dir.join(EIT_B_P_NAME);
    let q_path = runtime_dir.join(EIT_B_Q_NAME);
    let s_path = runtime_dir.join(EIT_B_S_NAME);
    let t_path = runtime_dir.join(EIT_B_T_NAME);
    let c1_png = runtime_dir.join("wolf_gnome_eit_b_c1.png");
    let c1_band = runtime_dir.join("wolf_gnome_eit_b_c1_control.png");
    let out_png = runtime_dir.join("wolf_gnome_eit_b_unused.png");
    for path in [&p_path, &q_path, &s_path, &t_path, &c1_png] {
        clear_evidence(path, SMOKE);
    }
    let (tc_x, tc_y) = tc_click_point();

    let body = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{TC_HELPERS}\n{EIT_B_BODY}");
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    eit_env(SMOKE, "b", &mut cmd, &runtime_dir, &EIT_B_READINGS);
    cmd.env("EIT_P", &p_path)
        .env("EIT_Q", &q_path)
        .env("EIT_S", &s_path)
        .env("EIT_T", &t_path)
        .env("EIT_QUERY", EIT_PALETTE_QUERY)
        .env("C1_PNG", &c1_png)
        .env("TC_X", tc_x.to_string())
        .env("TC_Y", tc_y.to_string());
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place theme command scenario");
    if !eit_leg_exit(status) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }
    let extents = read_output_extents(&cwd, SMOKE);

    // --- Preconditions ----------------------------------------------------------------
    assert_inside_extents(SMOKE, "the control's centre", (tc_x, tc_y), extents);
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&p_path, &q_path, &s_path, &t_path, &c1_png],
        codes: EIT_B_CODES,
    };
    evidence.require(&[&p_path, &q_path, &s_path, &t_path, &c1_png], "every leg");
    let (p_win, q_win, s_win, t_win) = (
        eit_win(&p_path, SMOKE),
        eit_win(&q_path, SMOKE),
        eit_win(&s_path, SMOKE),
        eit_win(&t_path, SMOKE),
    );
    assert!(
        p_win != q_win
            && s_win != p_win
            && s_win != q_win
            && ![p_win, q_win, s_win].contains(&t_win),
        "{SMOKE}: precondition: each <C-w>v must make a window of its own; P is {p_win}, Q \
         {q_win}, S {s_win} and T {t_win}"
    );
    let log = SlLog::read(SMOKE, &runtime_dir, &EIT_B_MARKERS);
    log.print(SMOKE);
    let whose = |label: &str| match label {
        "R4" | "R6" => (q_win, "Q"),
        "R8" => (s_win, "S"),
        "R10" => (t_win, "T"),
        _ => (p_win, "P"),
    };
    let [r1, r2, r3, r4, r5, r6, r7, r8, r9, r10] = EIT_B_READINGS.map(|(label, _)| {
        let (win, name) = whose(label);
        eit_answer(SMOKE, &log, label, win, name)
    });
    let c1 = tc_text(&c1_png, &c1_band, SMOKE);
    println!(
        "{SMOKE} readings: P {p_win}, Q {q_win}, S {s_win}, T {t_win}; R1 {r1:?}; R2 {r2:?}; R3 \
         {r3:?}; R4 {r4:?}; R5 {r5:?}; R6 {r6:?}; R7 {r7:?}; R8 {r8:?}; R9 {r9:?}; R10 {r10:?}; \
         the control reads C1 {c1:?}"
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    pt_check(
        &mut failures,
        "premise",
        r1.themes() == [PreviewTheme::Traditional],
        || {
            format!(
                "premise: P's first page must be in Traditional, the stored default of a fresh \
                 state directory; R1 is {r1:?}, whose face names {:?}",
                r1.themes()
            )
        },
    );
    pt_check(
        &mut failures,
        "EB1",
        r2.probe == "gone" && r2.themes() == [PreviewTheme::Modern],
        || {
            format!(
                ":WolfPreviewThemeModern on P must load its page in full in Modern: R2 must find \
                 the probe R1 set gone and the body in Modern's face alone; R2 is {r2:?}, whose \
                 face names {:?}",
                r2.themes()
            )
        },
    );
    pt_check(
        &mut failures,
        "EB2",
        c1.contains(TC_OCR_MODERN) && !c1.contains(TC_OCR_TRADITIONAL),
        || {
            format!(
                "after :WolfPreviewThemeModern, OCR of the header bar's control reads {c1:?}; \
                 want {TC_OCR_MODERN:?}, P's theme, and no {TC_OCR_TRADITIONAL:?}. The crop is \
                 {}.",
                c1_band.display()
            )
        },
    );
    for (id, reading, theme, what) in [
        (
            "EB3",
            &r3,
            PreviewTheme::Manuscript,
            "Preview Theme: Manuscript from the palette must load P's page in Manuscript",
        ),
        (
            "EB4",
            &r4,
            PreviewTheme::Manuscript,
            "Q, which never showed a page, must load its first in the stored default, \
             Manuscript",
        ),
        (
            "EB5",
            &r6,
            PreviewTheme::Modern,
            ":WolfPreviewThemeModern on Q must load Q's page in Modern",
        ),
    ] {
        pt_check(&mut failures, id, reading.themes() == [theme], || {
            format!(
                "{what}; the reading is {reading:?}, whose face names {:?}",
                reading.themes()
            )
        });
    }
    pt_check(
        &mut failures,
        "EB6",
        r7.probe == "kept" && r7.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "a command on Q must leave P's page alone: R7 must keep the probe R5 set, in \
                 Manuscript's face alone; R7 is {r7:?}, whose face names {:?}. A probe gone means \
                 P's page took a full load",
                r7.themes()
            )
        },
    );
    pt_check(
        &mut failures,
        "EB7",
        r8.themes() == [PreviewTheme::Modern],
        || {
            format!(
                "S, split from P after the focus came back to it, must load its first page in \
                 the default Q's command set, Modern; R8 is {r8:?}, whose face names {:?}. \
                 Manuscript means setting the header bar's control to P's theme ran Set Theme",
                r8.themes()
            )
        },
    );
    pt_check(
        &mut failures,
        "premise",
        r9.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "premise: back on P before the choice, P's page must be in Manuscript, the theme \
                 the header bar's control then shows and the choice picks; R9 is {r9:?}, whose \
                 face names {:?}",
                r9.themes()
            )
        },
    );
    pt_check(
        &mut failures,
        "EB8",
        r10.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "T, split from P once Manuscript, the theme the header bar's control showed, was \
                 chosen from it, must load its first page in Manuscript, the default that choice \
                 set; R10 is {r10:?}, whose face names {:?}. Modern, the default Q's command set, \
                 means a choice of the theme shown ran no Set Theme",
                r10.themes()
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

/// What GT3's exit codes mean, for failure messages.
const EIT_C_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line. 29: Neovim did not answer readback P, after Edit in Place. 30: `pkill \
     -STOP -P $app_pid -f WebKitWebProcess` matched no process of the app.";

/// GT3's readings, in order, and whether each sets the probe.
const EIT_C_READINGS: [(&str, bool); 1] = [("R1", false)];

/// The markers [`EIT_C_BODY`] writes to stderr, in order; each splits the cage log.
const EIT_C_MARKERS: [&str; 3] = ["EIT_C_M1_KILLED", "EIT_C_M2_TYPED", "EIT_C_M3_READ"];

/// Body of [`a_theme_load_whose_web_process_ends_presents_on_the_next_page_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// It opens [`EIT_FILE`] in the lone pane and runs `:WolfEditInPlace`; P. It writes the count of
/// the app's web processes as an [`EIT_PROCESSES_PREFIX`] line, stops them, types
/// `:WolfPreviewThemeModern`, kills them; M1. It appends `Q` to the heading and leaves insert mode;
/// M2, R1, M3.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `16` | R1 | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
/// | `29` | P | Neovim did not answer after Edit in Place |
/// | `30` | — | `pkill -STOP` matched no web process of the app |
const EIT_C_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome theme smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $EIT_DOC"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
read_back "$EIT_P" "[win_getid()]" 29

echo "$EIT_PROCESSES $(pgrep -c -P "$app_pid" -f WebKitWebProcess)" >&2
pkill -STOP -P "$app_pid" -f WebKitWebProcess || exit 30
nvim_ex "WolfPreviewThemeModern"
pkill -KILL -P "$app_pid" -f WebKitWebProcess
echo EIT_C_M1_KILLED >&2
sleep "$SETTLE"

wtype -- A
wtype -- Q
sleep "$EDIT_SETTLE"
wtype -k Escape
sleep "$FR_PAGE_SETTLE"
echo EIT_C_M2_TYPED >&2
page_script "$EIT_R1"
echo EIT_C_M3_READ >&2

hsend quit
exit 0
"#;

/// GT3: **a theme change's full load of an edit-in-place page, whose web process ends while it
/// is in flight, is followed by a load in that theme that a frame is presented to**
/// (`specs/edit-in-place.md#presenting-frames`).
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`EIT_C_BODY`] stops the app's web processes, so the full load
/// `:WolfPreviewThemeModern` hands the page's view neither starts nor finishes, then kills them
/// with that load in flight, and types a character into the heading. P reads `[win_getid()]`.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; P names a window; the markers are in order | precondition |
/// | EC1 | a line between M1 and M2 presents [`EIT_HEADING_UNIT`] with the typed `Q` in its row | behaviour |
/// | EC2 | R1 answers from P's window, and its face is Modern's alone | behaviour |
///
/// ## Premises
///
/// - The page's web process is a child of the app, which `pkill -P` reaches, as
///   `edit_in_place_menu` measured; `pkill -STOP` exits 30 when it reaches none, and the
///   [`EIT_PROCESSES_PREFIX`] line, which the readings print, counts them.
/// - A stopped web process holds a load handed to it in flight, unstarted.
/// - The end of a pane's web process with no full load in flight to it is followed by a new one
///   at the next pass, so EC1 tells a load left in flight, which presents nothing again, from one
///   the end ended.
#[test]
fn a_theme_load_whose_web_process_ends_presents_on_the_next_page_under_cage() {
    const SMOKE: &str = "a_theme_load_whose_web_process_ends_presents_on_the_next_page_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_eit_doc(SMOKE, &cwd);
    let p_path = runtime_dir.join("wolf_gnome_eit_c_p.txt");
    let out_png = runtime_dir.join("wolf_gnome_eit_c_unused.png");
    clear_evidence(&p_path, SMOKE);

    let body = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{EIT_C_BODY}");
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    eit_env(SMOKE, "c", &mut cmd, &runtime_dir, &EIT_C_READINGS);
    cmd.env("EIT_P", &p_path)
        .env("EIT_PROCESSES", EIT_PROCESSES_PREFIX);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place web-process scenario");
    if !eit_leg_exit(status) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&p_path],
        codes: EIT_C_CODES,
    };
    evidence.require(&[&p_path], "P");
    let p_win = eit_win(&p_path, SMOKE);
    // The page script of a view whose web process ended can fail, which `SlLog` takes for a
    // harness error, so R1 is read here and judged as EC2.
    let fr = FrLog::read(SMOKE, &runtime_dir, &EIT_C_MARKERS);
    fr.print(SMOKE);
    let cage_log = std::fs::read_to_string(&fr.path).unwrap_or_default();
    let processes = cage_log
        .lines()
        .find_map(|line| line.strip_prefix(EIT_PROCESSES_PREFIX).map(str::to_owned));
    let r1_line = cage_log
        .lines()
        .filter_map(|line| line.strip_prefix(SL_SCRIPT_PREFIX))
        .find(|line| line.contains("\"label\":\"R1\""));
    let r1 = r1_line.and_then(|line| {
        let (head, raw) = line.split_once(" answer=")?;
        (head == format!("win={p_win}")).then(|| EitReading::parse(raw))?
    });
    println!(
        "{SMOKE} readings: P {p_win}; the app's web processes before the stop {processes:?}; R1 \
         {r1_line:?}"
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let row = format!("{EIT_HEADING}Q");
    let after = fr.segment(p_win, 2);
    pt_check(
        &mut failures,
        "EC1",
        after
            .iter()
            .any(|line| line.presents(EIT_HEADING_UNIT, &[row.as_str(), ""])),
        || {
            format!(
                "after the web process ended with the theme's full load in flight, the page \
                 loaded after it must be presented the heading's row as {row:?}; P's lines \
                 between M1 and M2 are {}",
                fr_text(&after)
            )
        },
    );
    pt_check(
        &mut failures,
        "EC2",
        r1.as_ref()
            .is_some_and(|r1| r1.themes() == [PreviewTheme::Modern]),
        || {
            format!(
                "the page loaded after the web process ended must answer R1 from P's window \
                 {p_win} in P's theme, Modern; R1 is {r1:?}, from the line {r1_line:?}, None \
                 for none or a script that failed"
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        fr.path.display(),
        failures.join("\n")
    );
}

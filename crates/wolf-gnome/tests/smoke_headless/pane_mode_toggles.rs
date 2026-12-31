//! The header bar's pane mode group (`specs/window-toolbar.md`): it stands at the bar's end left
//! of the primary menu, a click on a toggle switches the active pane to its kind and one on the
//! selected toggle runs nothing, it follows a command run from Neovim, a text file and a
//! terminal disable it, and it shows the selected tab's pane. Its toggles find their symbolic
//! icons by name and carry their commands' titles.
//!
//! PT and PB launch the app and read the group off captures: each toggle's look is the dominant
//! colour of a band in its own margin, clear of its icon, which [`pm_toggle_band`] derives from
//! libadwaita 1.9.3's sizes under `cage`. The selected toggle is the one whose colour differs
//! from the other two, which match, and none is selected when all three match. A disabled group
//! is dimmed as a whole, so its three toggles match and differ from an enabled group's
//! unselected colour. The pane's kind is read from Neovim's readbacks and from OCR of the pane.
//!
//! PI2 runs no app: it runs this binary again inside a cage of its own, on the `#[ignore]`d
//! payload [`pane_mode_toggles_payload`], which builds the group and writes what its toggles
//! and the display's icon theme answer.

use adw::prelude::*;
use wolf_gnome::pane_mode_ui::PaneModeToggles;

use super::extras::{tab_bar_y, two_tab_x, EXTRAS_HELPERS};
use super::header_bar::{hb_column_ink, hb_dominant};
use super::preview_appearance::preview_theme_pane_area;
use super::recovery::with_nvim_pid_helper;
use super::sidebar_toggles::{tg_click_y, tg_header_band};
use super::terminal::pin_terminal_smoke_shell;
use super::titlebar::{TB_HEADER_BUTTON_CLEARANCE_PX, TB_TITLE_HALF_WIDTH_PX};
use super::*;

/// The scenario PI2 runs in its cage: this binary, on its payload alone.
const PM_SCENARIO: &str = r#"set -eu
exec "$PM_BIN" --exact pane_mode_toggles::pane_mode_toggles_payload --ignored --nocapture --test-threads=1
"#;

/// The variable naming the file the payload writes its lines to; unset, the payload does nothing.
const PM_OUT_ENV: &str = "WOLF_PM_OUT";

/// The payload's output file in the cage's runtime directory.
const PM_OUT_NAME: &str = "wolf_gnome_pm_toggles.txt";

/// The Markdown file PT switches. Its fifth line holds [`PM_OCR_TERM`] in a link's target, which
/// an Edit pane's grid draws and a page, rendered or edited in place with the cursor on line 1,
/// does not.
pub(crate) const PM_DOC_FILE: &str = "pmdoc.md";

/// The whole content of [`PM_DOC_FILE`].
const PM_DOC_BODY: &str =
    "# Pane modes\n\nA paragraph to show.\n\nSee [the notes](pmquince.md) now.";

/// The text file PT opens last, which disables the group.
pub(crate) const PM_TEXT_FILE: &str = "pmnotes.txt";

/// The whole content of [`PM_TEXT_FILE`].
const PM_TEXT_BODY: &str = "Plain notes.";

/// Lowercased substring OCR finds in the pane only while it is an Edit pane on [`PM_DOC_FILE`]:
/// a fragment of the raw link target `pmquince` of its fifth line, which `tesseract --psm 11`
/// reads on the grid's capture as `pmgquince`. No fixture is named for it, and the link's file
/// does not exist.
pub(crate) const PM_OCR_TERM: &str = "quince";

/// The start of every readback's file name under the cage's runtime directory; the scenario
/// appends the step's index and `.txt`. Its path is typed into the cmdline.
pub(crate) const PM_READ_PREFIX: &str = "wolf_gnome_pm_read_";

/// Captures of PT, under `XDG_RUNTIME_DIR`; the scenario appends the index and `.png`.
const PM_SWITCH_SHOT_PREFIX: &str = "wolf_gnome_pm_switch_";

/// Captures of PB; see [`PM_SWITCH_SHOT_PREFIX`].
const PM_TABS_SHOT_PREFIX: &str = "wolf_gnome_pm_tabs_";

/// How many captures and readbacks PT takes.
const PM_SWITCH_STEPS: usize = 8;

/// How many captures PB takes.
const PM_TABS_SHOTS: usize = 5;

/// The line PT writes to stderr before its click on the selected toggle, splitting the cage log.
const PM_MARKER: &str = "wolf-gnome pane mode smoke: a click on the selected toggle";

/// The settle after a step that loads a page, as `edit_in_place_menu.rs`'s `EM_PAGE_SETTLE`.
const PM_PAGE_SETTLE: &str = "3.0";

/// What the shell logs when Edit refuses, `refusal::refuse`'s `wolf-gnome: ` and the start of
/// `AppShell::edit_source`'s message, re-typed; Edit in Place's and Edit in Another Pane's
/// refusals do not hold its colon.
const PM_EDIT_REFUSAL: &str = "wolf-gnome: source not edited:";

/// The group's width under `cage` with libadwaita 1.9.3, about 114 px as measured: three
/// homogeneous toggles of an image button's size and the group's padding.
const PM_GROUP_WIDTH_PX: f64 = 114.0;

/// How far left of the output's right edge the group ends: the bar's 7 px end padding, `cage`'s
/// 108 px of window controls, a 6 px `TG_BAR_SPACING_PX`, the 34 px menu button and another
/// spacing, less the 1 px the bar's box overhangs, as a capture under `cage` measures it.
const PM_GROUP_RIGHT_INSET_PX: f64 = 160.0;

/// The group's first row in the 47 px header bar, which centres its 34 px height.
pub(crate) const PM_GROUP_TOP_PX: f64 = 6.0;

/// The group's height, an image button's.
const PM_GROUP_HEIGHT_PX: f64 = 34.0;

/// The columns of a toggle's look band, counted from the start of its third of the group: right
/// of the group's rounded end and its padding, left of the toggle's centred 16 px icon.
const PM_LOOK_X_PX: (f64, f64) = (4.0, 10.0);

/// The rows of a toggle's look band, counted from the group's top: inside the toggle's
/// background, clear of its rounded corners.
pub(crate) const PM_LOOK_Y_PX: (f64, f64) = (8.0, 26.0);

/// How far from its measured place the group's run of ink may start or end: half an image
/// button, as `header_bar.rs`'s start slack. A child packed between the group and the menu,
/// or the menu packed left of the group, moves an end by a spacing and a button, at least 40 px.
pub(crate) const PM_GROUP_SLACK_PX: f64 = 17.0;

/// How many of a column's group rows must differ from the bar's background for it to be ink, as
/// `header_bar.rs`'s `HB_INK_MIN_PER_COLUMN`.
const PM_INK_MIN_PER_COLUMN: usize = 2;

/// `index`, a toggle's index or a column, as an `f64`.
pub(crate) fn pm_f64(index: usize) -> f64 {
    f64::from(u32::try_from(index).expect("a toggle index or a column fits a u32"))
}

/// The group's left edge in output pixels: 1006, derived exactly from the constants.
pub(crate) fn pm_group_x0() -> f64 {
    exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED")
        - PM_GROUP_RIGHT_INSET_PX
        - PM_GROUP_WIDTH_PX
}

/// The centre of toggle `index`, counting from the left, in output pixels: 1025, 1063 and 1101,
/// derived exactly.
pub(crate) fn pm_toggle_x(index: usize) -> f64 {
    let third = PM_GROUP_WIDTH_PX / 3.0;
    pm_group_x0() + third * (pm_f64(index) + 0.5)
}

/// The look band of toggle `index`: [`PM_LOOK_X_PX`] into its third, [`PM_LOOK_Y_PX`] into the
/// group's rows.
fn pm_toggle_band(index: usize) -> SampleRect {
    let start = pm_group_x0() + PM_GROUP_WIDTH_PX / 3.0 * pm_f64(index);
    SampleRect {
        x0: pixel_index(start + PM_LOOK_X_PX.0, "a look band's first column"),
        x1: pixel_index(start + PM_LOOK_X_PX.1, "a look band's last column"),
        y0: pixel_index(PM_GROUP_TOP_PX + PM_LOOK_Y_PX.0, "a look band's first row"),
        y1: pixel_index(PM_GROUP_TOP_PX + PM_LOOK_Y_PX.1, "a look band's last row"),
    }
}

/// The group's rows, the rows a column's ink is counted over.
pub(crate) fn pm_group_rows() -> SampleRect {
    SampleRect {
        x0: 0,
        x1: 0,
        y0: pixel_index(PM_GROUP_TOP_PX, "the group's first row"),
        y1: pixel_index(PM_GROUP_TOP_PX + PM_GROUP_HEIGHT_PX, "the group's last row"),
    }
}

/// The header span the titlebar smokes read as the bar's own fill, right of the title band:
/// its dominant colour is the bar's background.
pub(crate) fn pm_bar_span() -> SampleRect {
    let width = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let rows = tg_header_band();
    SampleRect {
        x0: pixel_index(
            width / 2.0 + TB_TITLE_HALF_WIDTH_PX,
            "the bar span's first column",
        ),
        x1: pixel_index(
            width - TB_HEADER_BUTTON_CLEARANCE_PX,
            "the bar span's last column",
        ),
        y0: rows.y0,
        y1: rows.y1,
    }
}

/// What the group shows in one capture, read from its toggles' three colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    /// One toggle's colour differs from the other two, which match.
    Selected(usize),
    /// All three match: no toggle is selected.
    NoneSelected,
    /// No two match: no state of the group, such as a hover look or a tooltip over it.
    Unreadable,
}

/// One capture's reading of the group.
struct GroupLook {
    colours: [Rgb8; 3],
    look: Look,
}

impl GroupLook {
    /// Reads the group off `capture`.
    fn read(capture: &Capture) -> GroupLook {
        let colours: [Rgb8; 3] =
            std::array::from_fn(|i| hb_dominant(capture, pm_toggle_band(i), "a look band").0);
        let [a, b, c] = colours;
        let look = match (a == b, b == c, a == c) {
            (true, true, _) => Look::NoneSelected,
            (false, true, _) => Look::Selected(0),
            (_, false, true) => Look::Selected(1),
            (true, false, false) => Look::Selected(2),
            _ => Look::Unreadable,
        };
        GroupLook { colours, look }
    }

    /// The colour of a toggle that is not selected, when one is.
    fn unselected(&self) -> Option<Rgb8> {
        match self.look {
            Look::Selected(i) => Some(self.colours[(i + 1) % 3]),
            _ => None,
        }
    }
}

/// The maximal runs of ink columns of `capture`'s group rows from `x0` to the output's edge,
/// against the bar's background `bg`, as `(first, last)`.
pub(crate) fn pm_ink_runs(capture: &Capture, x0: usize, bg: Rgb8) -> Vec<(usize, usize)> {
    let rows = pm_group_rows();
    let mut runs = Vec::new();
    let mut start = None;
    for x in x0..capture.width {
        let ink = hb_column_ink(capture, x, rows, bg) >= PM_INK_MIN_PER_COLUMN;
        match (ink, start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                runs.push((s, x - 1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        runs.push((s, capture.width - 1));
    }
    runs
}

/// A readback's lines joined by spaces, or `None` when the scenario never got it written.
fn pm_readback(path: &Path, smoke: &str) -> Option<String> {
    path.exists().then(|| {
        read_readback(path, smoke)
            .lines()
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// PT's readback of step `k`, or a panic saying that step's keys never reached Neovim.
fn pm_require<'a>(smoke: &str, n: &'a [Option<String>], reads: &[PathBuf], k: usize) -> &'a str {
    n[k].as_deref().unwrap_or_else(|| {
        panic!(
            "{smoke}: N{k} was never written, so the keys typed after step {k}'s action never \
             reached Neovim: a click left the keyboard focus on the group or elsewhere, or \
             Neovim stopped answering. Readback expected at {}.",
            reads[k].display()
        )
    })
}

/// The paths of `count` files named `<prefix><index>.<ext>` under `runtime`, each cleared first.
fn pm_paths(runtime: &Path, prefix: &str, ext: &str, count: usize, smoke: &str) -> Vec<PathBuf> {
    (0..count)
        .map(|index| {
            let path = runtime.join(format!("{prefix}{index}.{ext}"));
            clear_evidence(&path, smoke);
            path
        })
        .collect()
}

/// The payload PI2 runs inside its cage: builds the group as the window does, and writes to
/// `WOLF_PM_OUT` one tab-separated line per toggle, in index order: its name, its tooltip, its
/// icon name, and for that name the default display's icon theme's `has_icon`, and its 16 px
/// lookup's `is_symbolic` and file path.
///
/// It returns at once when `WOLF_PM_OUT` is unset, so a run of the ignored tests outside PI2's
/// cage passes it.
#[test]
#[ignore = "PI2's payload, run inside its cage by its driver"]
fn pane_mode_toggles_payload() {
    const PAYLOAD: &str = "pane_mode_toggles::pane_mode_toggles_payload";
    let Some(out) = std::env::var_os(PM_OUT_ENV) else {
        return;
    };
    adw::init().unwrap_or_else(|e| panic!("{PAYLOAD}: libadwaita did not initialise: {e}"));
    let toggles = PaneModeToggles::build();
    let group = toggles
        .widget()
        .downcast::<adw::ToggleGroup>()
        .unwrap_or_else(|w| {
            panic!(
                "{PAYLOAD}: the group is a {}, not a toggle group",
                w.type_()
            )
        });
    let display = gtk::gdk::Display::default()
        .unwrap_or_else(|| panic!("{PAYLOAD}: no default display inside the cage"));
    let theme = gtk::IconTheme::for_display(&display);
    let mut lines = String::new();
    for index in 0..group.n_toggles() {
        let toggle = group
            .toggle(index)
            .unwrap_or_else(|| panic!("{PAYLOAD}: the group has no toggle {index}"));
        let name = toggle.name().to_string();
        let tooltip = toggle.tooltip().to_string();
        let icon = toggle
            .icon_name()
            .map(|n| n.to_string())
            .unwrap_or_default();
        let has = theme.has_icon(&icon);
        let paintable = theme.lookup_icon(
            &icon,
            &[],
            16,
            1,
            gtk::TextDirection::Ltr,
            gtk::IconLookupFlags::empty(),
        );
        let file = paintable
            .file()
            .and_then(|f| f.path())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let symbolic = paintable.is_symbolic();
        lines.push_str(&format!(
            "{name}\t{tooltip}\t{icon}\t{has}\t{symbolic}\t{file}\n"
        ));
    }
    std::fs::write(&out, lines).unwrap_or_else(|e| {
        panic!(
            "{PAYLOAD}: failed to write {}: {e}",
            Path::new(&out).display()
        )
    });
}

/// **PI2. The group's toggles are Edit, Edit in Place and Preview, each with its command's
/// title as its tooltip and a symbolic icon the display's icon theme finds by name in the
/// checkout's `resources/icons/toolbar/`.**
///
/// It runs [`pane_mode_toggles_payload`] in a cage, which builds the group as the window does
/// and asks the default display's icon theme for each toggle's icon. The test binary has no
/// `share/wolf/icons` beside it, so the checkout's directory is the one the group adds.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | the cage exits 0 and the payload wrote its lines | precondition |
/// | 2 | the toggles are `edit`, `edit-in-place` and `preview`, in that order | discriminator |
/// | 3 | each tooltip is the registry's title and the title the spec names | discriminator |
/// | 4 | each icon name is `pane-mode-<kind>-symbolic` | discriminator |
/// | 5 | each icon is found, symbolic, at the checkout's file of its name | discriminator |
#[test]
fn pane_mode_toggles_find_their_icons_by_name_under_cage() {
    const SMOKE: &str = "pane_mode_toggles_find_their_icons_by_name_under_cage";
    let runtime_dir = require_smoke_env();
    let out = runtime_dir.join(PM_OUT_NAME);
    clear_evidence(&out, SMOKE);
    let exe = std::env::current_exe()
        .unwrap_or_else(|e| panic!("{SMOKE}: this test binary's own path is unknown: {e}"));

    let status = cage_command(PM_SCENARIO, &make_temp_cwd(), &runtime_dir)
        .env("PM_BIN", &exe)
        .env(PM_OUT_ENV, &out)
        .status()
        .unwrap_or_else(|e| panic!("{SMOKE}: failed to spawn `cage` for the payload: {e}"));
    assert!(
        status.success(),
        "{SMOKE}: the cage running the payload exited {status}. A 101 is the payload panicking, \
         and its message in the cage log names libadwaita's init, the group's build or a toggle; \
         any other code is the cage, its bus or the scenario failing around the payload."
    );
    assert!(
        out.exists(),
        "{SMOKE}: the cage exited 0 but the payload wrote nothing to {}: its `--exact` name \
         matched no test, so no group was built.",
        out.display()
    );
    let text = read_readback(&out, SMOKE);
    eprintln!("{SMOKE} readings: the payload wrote:\n{text}");
    let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();

    let names: Vec<&str> = rows.iter().map(|r| r[0]).collect();
    assert_eq!(
        names,
        ["edit", "edit-in-place", "preview"],
        "{SMOKE}: the group's toggles, in index order, must be Edit, Edit in Place and Preview, \
         left to right as the spec has them. Another order means the group is built from the \
         modes in another order; fewer or more means a toggle is missing or doubled."
    );

    let toolbar = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/icons/toolbar");
    let expected = [
        (wolf_core::Command::Edit, "Edit", "pane-mode-edit-symbolic"),
        (
            wolf_core::Command::EditInPlace,
            "Edit in Place",
            "pane-mode-edit-in-place-symbolic",
        ),
        (
            wolf_core::Command::Preview,
            "Preview",
            "pane-mode-preview-symbolic",
        ),
    ];
    for (row, (command, title, icon)) in rows.iter().zip(expected) {
        let &[name, tooltip, icon_name, has, symbolic, file] = row.as_slice() else {
            panic!(
                "{SMOKE}: a payload line holds {} fields, not 6: {row:?}",
                row.len()
            );
        };
        assert_eq!(
            (tooltip, tooltip),
            (command.spec().title, title),
            "{SMOKE}: the {name} toggle's tooltip must be its command's registry title, \
             {title:?}. The registry's title alone matching means the spec's name changed in \
             the registry; neither matching means the tooltip is not read from the registry, \
             or is the toggle's name."
        );
        assert_eq!(
            icon_name, icon,
            "{SMOKE}: the {name} toggle's icon must be named {icon:?}: without `-symbolic` GTK \
             draws the file's own fill, not the header bar's text colour."
        );
        let want = std::fs::canonicalize(toolbar.join(format!("{icon}.svg")))
            .unwrap_or_else(|e| panic!("{SMOKE}: the checkout has no {icon}.svg: {e}"));
        let found = std::fs::canonicalize(file).ok();
        assert!(
            has == "true" && symbolic == "true" && found.as_deref() == Some(want.as_path()),
            "{SMOKE}: the display's icon theme must find {icon:?} as a symbolic icon at {}; it \
             answered has_icon {has}, is_symbolic {symbolic}, file {file:?}. has_icon false, with \
             GTK's missing-image file, means the group added no directory to the theme's search \
             path, or one without the file; a file elsewhere means an installed theme holds an \
             icon of that name and wins over the app's own.",
            want.display()
        );
    }
}

/// Body of [`pane_mode_toggles_switch_and_follow_the_pane_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`]: each step is ended by a readback `N<k>` of
/// whether Neovim's buffer is a preview's, its window's `&l:scrolloff` and the buffer's name,
/// then a capture `P<k>`. A readback that never lands is left missing, and the smoke says which
/// step's keys did not reach Neovim.
///
/// Each click parks the pointer back over the pane, so no hover look or tooltip reaches a
/// capture.
const PM_SWITCH_BODY: &str = r#"
pm_click() {
    hsend motion "$1" "$PM_CLICK_Y"
    hsend press "$BTN_LEFT"
    hsend release "$BTN_LEFT"
    hsend motion "$PROBE_X" "$PROBE_Y"
}

# $1 is the step's index.
pm_step() {
    nvim_ex "call writefile([string(exists('b:wolf_preview_source')), string(&l:scrolloff), expand('%:t')], '$PM_READ$1.txt')"
    wait_file "$PM_READ$1.txt" || true
    grim "$PM_SHOT$1.png"
}

nvim_ex "e $PM_DOC"
nvim_ex "1"
pm_step 0

pm_click "$PM_EDIT_IN_PLACE_X"
sleep "$PM_PAGE_SETTLE"
pm_step 1

pm_click "$PM_EDIT_X"
sleep "$SETTLE"
pm_step 2

pm_click "$PM_PREVIEW_X"
sleep "$PM_PAGE_SETTLE"
pm_step 3

pm_click "$PM_EDIT_X"
sleep "$SETTLE"
pm_step 4

echo "$PM_MARKER" >&2
pm_click "$PM_EDIT_X"
sleep "$SETTLE"
pm_step 5

nvim_ex "WolfPreview"
sleep "$PM_PAGE_SETTLE"
pm_step 6

nvim_ex "WolfEdit"
nvim_ex "e $PM_TEXT"
pm_step 7

hsend quit
exit 0
"#;

/// **PT. A click on each toggle switches the pane to its kind, a click on the selected one runs
/// nothing, and the group follows a command run from Neovim and disables on a text file.**
///
/// One tab on [`PM_DOC_FILE`], with the cursor on line 1. The readback `N<k>` gives Neovim's
/// side: `exists('b:wolf_preview_source')` is `1` in a preview's scratch buffer, and the
/// window's `&l:scrolloff` reads `0` while `runtime/nvim/init.lua` has it on its in-place list
/// and `-1` after it leaves the list on the buffer it shows, as `tools/nvim-probe.sh --wolf`
/// measured through `_G.wolf_set_in_place`, `_G.wolf_open_preview` and `_G.wolf_edit_source`.
/// OCR of the pane gives the front-end's side: [`PM_OCR_TERM`] is drawn by an Edit pane's grid
/// and by no page.
///
/// No step goes from Edit in Place straight to Preview. That leaves the list on the preview's
/// scratch, and the window then reads `0` again on [`PM_DOC_FILE`] after Edit, as
/// `notes/runtime-nvim-decisions-edit-in-place.md#the-refit` says, so N could not tell that Edit
/// pane from one in place.
///
/// | step | action | N | group |
/// | --- | --- | --- | --- |
/// | 0 | `:e`, `:1` | `0 -1 pmdoc.md` | Edit |
/// | 1 | click Edit in Place | `0 0 pmdoc.md` | Edit in Place |
/// | 2 | click Edit | `0 -1 pmdoc.md` | Edit |
/// | 3 | click Preview | `1 -1 …` | Preview |
/// | 4 | click Edit | `0 -1 pmdoc.md` | Edit |
/// | 5 | the marker, click Edit | as N4 | Edit |
/// | 6 | `:WolfPreview` | `1 -1 …` | Preview |
/// | 7 | `:WolfEdit`, `:e pmnotes.txt` | `0 -1 pmnotes.txt` | disabled |
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | N0's `&l:scrolloff` is -1, so a plain pane's readback is told from one in place | precondition |
/// | PT0 | P0's run of ink holding the middle toggle's centre starts and ends within [`PM_GROUP_SLACK_PX`] of the group's measured edges | discriminator |
/// | PT1 | P0 selects Edit; N0 is `0 -1 pmdoc.md`; P0's pane holds [`PM_OCR_TERM`] | discriminator |
/// | PT2 | N1 exists and is `0 0 pmdoc.md`; P1 selects Edit in Place; P1's pane lacks the term | discriminator |
/// | PT8 | N2 is `0 -1 pmdoc.md`; P2 selects Edit; P2's pane holds the term | discriminator |
/// | PT3 | N3 starts `1 -1`; P3 selects Preview; P3's pane lacks the term | discriminator |
/// | PT4 | N4 is `0 -1 pmdoc.md`; P4 selects Edit; P4's pane holds the term | discriminator |
/// | PT5 | N5 equals N4; P5 selects Edit; no Edit refusal follows the marker in the cage log | discriminator |
/// | PT6 | N6 starts `1 -1`; P6 selects Preview | discriminator |
/// | PT7 | N7 is `0 -1 pmnotes.txt`; P7's toggles match and differ from P0's unselected colour | discriminator |
#[test]
fn pane_mode_toggles_switch_and_follow_the_pane_under_cage() {
    const SMOKE: &str = "pane_mode_toggles_switch_and_follow_the_pane_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[(PM_DOC_FILE, PM_DOC_BODY), (PM_TEXT_FILE, PM_TEXT_BODY)],
    );

    let reads = pm_paths(&runtime_dir, PM_READ_PREFIX, "txt", PM_SWITCH_STEPS, SMOKE);
    let shots = pm_paths(
        &runtime_dir,
        PM_SWITCH_SHOT_PREFIX,
        "png",
        PM_SWITCH_STEPS,
        SMOKE,
    );
    let read_prefix = runtime_dir.join(PM_READ_PREFIX);
    let shot_prefix = runtime_dir.join(PM_SWITCH_SHOT_PREFIX);

    let xs: [i64; 3] = std::array::from_fn(|i| pixel_target(pm_toggle_x(i), "a toggle's x"));
    let click_y = pixel_target(tg_click_y(), "the toggles' y");
    let [edit_x, in_place_x, preview_x] = xs.map(|x| x.to_string());
    let click_y_env = click_y.to_string();

    let body = format!("{EXTRAS_HELPERS}\n{PM_SWITCH_BODY}");
    let status = run_pointer_scenario(
        &body,
        &cwd,
        &runtime_dir,
        &shots[PM_SWITCH_STEPS - 1],
        &[
            ("PM_DOC", OsStr::new(PM_DOC_FILE)),
            ("PM_TEXT", OsStr::new(PM_TEXT_FILE)),
            ("PM_READ", read_prefix.as_os_str()),
            ("PM_SHOT", shot_prefix.as_os_str()),
            ("PM_MARKER", OsStr::new(PM_MARKER)),
            ("PM_PAGE_SETTLE", OsStr::new(PM_PAGE_SETTLE)),
            ("PM_EDIT_X", OsStr::new(&edit_x)),
            ("PM_EDIT_IN_PLACE_X", OsStr::new(&in_place_x)),
            ("PM_PREVIEW_X", OsStr::new(&preview_x)),
            ("PM_CLICK_Y", OsStr::new(&click_y_env)),
        ],
    );
    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &shots[PM_SWITCH_STEPS - 1]);
    let extents = read_output_extents(&cwd, SMOKE);
    for (x, what) in xs.iter().zip(["Edit", "Edit in Place", "Preview"]) {
        assert_inside_extents(SMOKE, what, (*x, click_y), extents);
    }

    let n: Vec<Option<String>> = reads.iter().map(|p| pm_readback(p, SMOKE)).collect();
    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    let pane = SampleRect {
        x0: pixel_index(area_x, "the pane area's first column"),
        x1: pixel_index(area_x + area_w, "the pane area's last column"),
        y0: pixel_index(area_y, "the pane area's first row"),
        y1: pixel_index(area_y + area_h, "the pane area's last row"),
    };
    let mut looks = Vec::new();
    let mut holds = Vec::new();
    for (k, shot) in shots.iter().enumerate() {
        assert_png_present(SMOKE, shot);
        let capture = decode_capture(shot, SMOKE, &format!("P{k}"));
        let look = GroupLook::read(&capture);
        let crop = runtime_dir.join(format!("{PM_SWITCH_SHOT_PREFIX}{k}_pane.png"));
        let text = ocr_band_to_lowercase(shot, pane, &crop, SMOKE);
        let held = text.contains(PM_OCR_TERM);
        eprintln!(
            "{SMOKE} readings: P{k} toggles {:?} read {:?}; the pane holds {PM_OCR_TERM:?} \
             {held}; N{k} {:?}",
            look.colours, look.look, n[k]
        );
        looks.push(look);
        holds.push(held);
    }
    let p0 = decode_capture(&shots[0], SMOKE, "P0");
    let (bg, share) = hb_dominant(&p0, pm_bar_span(), "the bar's span right of the title");
    let runs = pm_ink_runs(&p0, pm_bar_span().x0, bg);
    eprintln!(
        "{SMOKE} readings: P0's bar background {bg:?} at {share:.3} of its span; ink runs of the \
         group's rows from x {}: {runs:?}",
        pm_bar_span().x0
    );

    let shows = |k: usize, mode: usize, name: &str, causes: &str| {
        assert_eq!(
            looks[k].look,
            Look::Selected(mode),
            "{SMOKE}: P{k} must show {name} selected, toggle {mode}; its toggles read {:?}, \
             {:?}. NoneSelected means no group is drawn there or it is disabled; another toggle \
             means the group shows another kind than the pane's; Unreadable means a hover look, \
             a tooltip or something else covers the group. {causes} Capture kept at {}.",
            looks[k].colours,
            looks[k].look,
            shots[k].display()
        );
    };
    let readback = |k: usize| pm_require(SMOKE, &n, &reads, k);

    // --- Precondition: a plain pane's scrolloff reads -1 ------------------------------
    let n0 = readback(0);
    assert_eq!(
        n0.split(' ').nth(1),
        Some("-1"),
        "{SMOKE}: precondition: N0 is {n0:?}, whose second field is the plain pane's window's \
         `&l:scrolloff`, which must read -1 so that 0 tells a window on init.lua's in-place \
         list from it. Another value means init.lua sets the option on every window, and N1 \
         could not tell an Edit in place pane from an Edit pane."
    );

    // --- PT0: the group stands at the bar's end, left of the menu --------------------
    let middle = pixel_index(pm_toggle_x(1), "the middle toggle's centre");
    let run = runs.iter().find(|(a, b)| (*a..=*b).contains(&middle));
    let x0 = pm_group_x0();
    let x1 = x0 + PM_GROUP_WIDTH_PX;
    let placed = run.is_some_and(|&(a, b)| {
        (pm_f64(a) - x0).abs() <= PM_GROUP_SLACK_PX
            && (pm_f64(b + 1) - x1).abs() <= PM_GROUP_SLACK_PX
    });
    assert!(
        placed,
        "{SMOKE}: PT0: in P0's group rows the run of ink holding the middle toggle's centre, x = \
         {middle}, is {run:?}, which must start within {PM_GROUP_SLACK_PX} px of x = {x0} and \
         end within it of x = {x1}. None means no group is drawn there; a run that ends about \
         40 px further right means the menu stands left of the group; one that starts about 40 \
         px further left means a child stands between the group and the menu. Ink runs of the \
         rows: {runs:?}. Capture kept at {}.",
        shots[0].display()
    );

    // --- PT1: launch on Markdown selects Edit -----------------------------------------
    shows(0, 0, "Edit", "The pane is an Edit pane on Markdown here.");
    assert_eq!(
        n0, "0 -1 pmdoc.md",
        "{SMOKE}: PT1: N0, Neovim's preview flag, the window's scrolloff and its buffer, must \
         read a plain window on {PM_DOC_FILE}"
    );
    assert!(
        holds[0],
        "{SMOKE}: PT1: P0's pane must draw {PM_OCR_TERM:?}, the raw link target an Edit pane's \
         grid shows. Its absence means the grid conceals link targets or the OCR misreads the \
         term, and the pane readings below cannot tell a grid from a page. Crop kept beside {}.",
        shots[0].display()
    );

    // --- PT2: a click on Edit in Place -------------------------------------------------
    let n1 = readback(1);
    assert_eq!(
        n1, "0 0 pmdoc.md",
        "{SMOKE}: PT2: after the click on Edit in Place, N1 must read a window on init.lua's \
         in-place list on {PM_DOC_FILE}. `0 -1` means the click ran nothing or another command; \
         `1 -1` means it ran Preview."
    );
    shows(
        1,
        1,
        "Edit in Place",
        "With N1 right, the group does not follow the pane.",
    );
    assert!(
        !holds[1],
        "{SMOKE}: PT2: P1's pane still draws {PM_OCR_TERM:?}, so it shows the grid and not the \
         page with N1 {n1:?}. Capture kept at {}.",
        shots[1].display()
    );

    // --- PT8: a click on Edit from Edit in Place ------------------------------------------
    let n2 = readback(2);
    assert_eq!(
        n2, "0 -1 pmdoc.md",
        "{SMOKE}: PT8: after the click on Edit from Edit in Place, N2 must read a plain window \
         on {PM_DOC_FILE}, off init.lua's in-place list. `0 0` means the click ran nothing or \
         Edit in Place; `1 -1` means it ran Preview."
    );
    shows(
        2,
        0,
        "Edit",
        "With N2 right, the group does not follow the pane.",
    );
    assert!(
        holds[2],
        "{SMOKE}: PT8: P2's pane lacks {PM_OCR_TERM:?}, so it shows no grid with N2 {n2:?}. \
         Crop kept beside {}.",
        shots[2].display()
    );

    // --- PT3: a click on Preview ---------------------------------------------------------
    let n3 = readback(3);
    assert!(
        n3.starts_with("1 -1"),
        "{SMOKE}: PT3: after the click on Preview, N3 is {n3:?}, which must start `1 -1`, a \
         preview's scratch buffer. `0 -1` means the click ran nothing or Edit; `0 0` means it \
         ran Edit in Place."
    );
    shows(
        3,
        2,
        "Preview",
        "With N3 right, the group does not follow the pane.",
    );
    assert!(
        !holds[3],
        "{SMOKE}: PT3: P3's pane still draws {PM_OCR_TERM:?}, so it shows a grid with N3 {n3:?}. \
         Capture kept at {}.",
        shots[3].display()
    );

    // --- PT4: a click on Edit from the preview ----------------------------------------------
    let n4 = readback(4);
    assert_eq!(
        n4, "0 -1 pmdoc.md",
        "{SMOKE}: PT4: after the click on Edit from the preview, N4 must read a plain window on \
         {PM_DOC_FILE}. `1 -1` means the click ran nothing or Preview; `0 0` means it ran Edit \
         in Place."
    );
    shows(
        4,
        0,
        "Edit",
        "With N4 right, the group does not follow the pane.",
    );
    assert!(
        holds[4],
        "{SMOKE}: PT4: P4's pane lacks {PM_OCR_TERM:?}, so it shows no grid with N4 {n4:?}. \
         Crop kept beside {}.",
        shots[4].display()
    );

    // --- PT5: a click on the selected toggle runs nothing ---------------------------------
    let n5 = readback(5);
    assert_eq!(
        n5, n4,
        "{SMOKE}: PT5: N5, after a click on the selected Edit, must equal N4: the pane must not \
         change. `0 0` means it ran Edit in Place."
    );
    shows(
        5,
        0,
        "Edit",
        "The click on the selected toggle changed what it shows.",
    );
    let log_path = runtime_dir.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&log_path)
        .unwrap_or_else(|e| panic!("{SMOKE}: could not read {}: {e}", log_path.display()));
    let after = log.split_once(PM_MARKER).map(|(_, rest)| rest);
    let refusals: Vec<&str> = after
        .map(|rest| {
            rest.lines()
                .filter(|l| l.contains(PM_EDIT_REFUSAL))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        after.is_some() && refusals.is_empty(),
        "{SMOKE}: PT5: after the marker {PM_MARKER:?} the cage log at {} must hold no line \
         holding {PM_EDIT_REFUSAL:?}; marker found {}, such lines {refusals:?}. A refusal means \
         the click on the selected Edit ran the Edit command, which an Edit pane refuses.",
        log_path.display(),
        after.is_some()
    );

    // --- PT6: the group follows a command run from Neovim -----------------------------
    let n6 = readback(6);
    assert!(
        n6.starts_with("1 -1"),
        "{SMOKE}: PT6: after `:WolfPreview`, N6 is {n6:?}, which must start `1 -1`."
    );
    shows(
        6,
        2,
        "Preview",
        "The group does not follow a command that does not come through it.",
    );

    // --- PT7: a text file disables the group ------------------------------------------
    let n7 = readback(7);
    assert_eq!(
        n7, "0 -1 pmnotes.txt",
        "{SMOKE}: PT7: after `:WolfEdit` and `:e {PM_TEXT_FILE}`, N7 must read a plain window \
         on the text file"
    );
    let unselected = looks[0]
        .unselected()
        .expect("PT1 established that P0 selects a toggle");
    assert!(
        looks[7].look == Look::NoneSelected && looks[7].colours[0] != unselected,
        "{SMOKE}: PT7: on a text file the group must be disabled: its toggles {:?} must match \
         and differ from P0's unselected colour {unselected:?}. Selected means it still offers \
         a switch the file cannot take; three toggles at the unselected colour mean nothing is \
         selected but the group is still enabled. Capture kept at {}.",
        looks[7].colours,
        shots[7].display()
    );
}

/// Body of [`pane_mode_toggles_follow_the_selected_tab_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and `recovery::with_nvim_pid_helper`'s helper.
///
/// Five captures, `Q0` at launch on tab 1's terminal, `Q1` on the new tab, `Q2` after its
/// `:WolfPreview`, `Q3` after a click on tab 1 and `Q4` after one on tab 2. No readback
/// follows the click on tab 1, whose keys go to its shell. `wait_nvim_count` exits 14 when New
/// Tab starts no second Neovim; a readback that never lands is left missing.
const PM_TABS_BODY: &str = r#"
sleep "$SETTLE"
grim "${PM_SHOT}0.png"

wtype -M ctrl -M shift -k t -m shift -m ctrl
wait_nvim_count 2 14 "after New Tab"
sleep "$TABS_BAR_SETTLE"
nvim_ex "call writefile([&filetype, expand('%:t')], '$PM_R1')"
wait_file "$PM_R1" || true
grim "${PM_SHOT}1.png"

nvim_ex "WolfPreview"
sleep "$PM_PAGE_SETTLE"
nvim_ex "call writefile([string(exists('b:wolf_preview_source'))], '$PM_R2')"
wait_file "$PM_R2" || true
grim "${PM_SHOT}2.png"

click_tab "$PM_TAB0_X" "$PM_TAB_Y"
grim "${PM_SHOT}3.png"

click_tab "$PM_TAB1_X" "$PM_TAB_Y"
grim "${PM_SHOT}4.png"

hsend quit
exit 0
"#;

/// **PB. The group shows the selected tab's active pane: disabled on a terminal, Edit on a new
/// tab, Preview once that tab previews, and each again when its tab is selected again.**
///
/// Two tabs under `gtk-titlebar-style: native`, since it clicks the tab bar's row. Tab 1's pane
/// shows the `WOLF_SMOKE_TERMINAL` shell; tab 2 is New Tab's empty tab, whose `Untitled.md`
/// buffer is Markdown. The readbacks `R1`, the new tab's `&filetype` and buffer name, and `R2`,
/// whether its buffer is a preview's once it ran `:WolfPreview`, give Neovim's side.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | R1 is `markdown Untitled.md` and R2 is `1` | precondition |
/// | PB1 | Q1, the new tab, selects Edit | discriminator |
/// | PB2 | Q0, tab 1's terminal, has its toggles matching and differing from Q1's unselected colour | discriminator |
/// | PB3 | Q2 selects Preview | discriminator |
/// | PB4 | Q3, tab 1 selected again, reads Q0's colours | discriminator |
/// | PB5 | Q4, tab 2 selected again, selects Preview | discriminator |
#[test]
fn pane_mode_toggles_follow_the_selected_tab_under_cage() {
    const SMOKE: &str = "pane_mode_toggles_follow_the_selected_tab_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let shots = pm_paths(
        &runtime_dir,
        PM_TABS_SHOT_PREFIX,
        "png",
        PM_TABS_SHOTS,
        SMOKE,
    );
    let shot_prefix = runtime_dir.join(PM_TABS_SHOT_PREFIX);
    let r1 = runtime_dir.join(format!("{PM_READ_PREFIX}tabs_r1.txt"));
    let r2 = runtime_dir.join(format!("{PM_READ_PREFIX}tabs_r2.txt"));
    for path in [&r1, &r2] {
        clear_evidence(path, SMOKE);
    }
    let tab0_x = two_tab_x(0).to_string();
    let tab1_x = two_tab_x(1).to_string();
    let tab_y = tab_bar_y().to_string();

    let body = with_nvim_pid_helper(&format!("{EXTRAS_HELPERS}\n{PM_TABS_BODY}"));
    let last = &shots[PM_TABS_SHOTS - 1];
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, last);
    cmd.env(
        "WOLF_CONFIG_DIR",
        titlebar_pinned_config_dir(&cwd, GTK_TITLEBAR_NATIVE),
    )
    .env("WOLF_SMOKE_TERMINAL", "/bin/sh")
    .env("PM_SHOT", &shot_prefix)
    .env("PM_R1", &r1)
    .env("PM_R2", &r2)
    .env("PM_PAGE_SETTLE", PM_PAGE_SETTLE)
    .env("PM_TAB0_X", &tab0_x)
    .env("PM_TAB1_X", &tab1_x)
    .env("PM_TAB_Y", &tab_y);
    pin_terminal_smoke_shell(&mut cmd);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless pane mode tab scenario");
    assert!(
        status.code() != Some(14),
        "{SMOKE}: the scenario exited 14: New Tab started no second Neovim, so Ctrl+Shift+T did \
         not reach the app from tab 1's terminal pane; the cage log's `wait_nvim_count` lines \
         give the count."
    );
    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, last);

    let looks: Vec<GroupLook> = shots
        .iter()
        .enumerate()
        .map(|(k, shot)| {
            assert_png_present(SMOKE, shot);
            let look = GroupLook::read(&decode_capture(shot, SMOKE, &format!("Q{k}")));
            eprintln!(
                "{SMOKE} readings: Q{k} toggles {:?} read {:?}",
                look.colours, look.look
            );
            look
        })
        .collect();
    let read1 = pm_readback(&r1, SMOKE);
    let read2 = pm_readback(&r2, SMOKE);
    eprintln!("{SMOKE} readings: R1 {read1:?}, R2 {read2:?}");

    // --- Precondition: the new tab's buffer is Markdown and previews ------------------
    let untitled = format!("markdown {}", wolf_gnome::save_ui::UNTITLED_SAVE_NAME);
    assert_eq!(
        read1.as_deref(),
        Some(untitled.as_str()),
        "{SMOKE}: precondition: R1, the new tab's filetype and buffer, must be {untitled:?}. \
         None means the keys never reached the new tab's Neovim; another buffer or filetype \
         means New Tab opened something other than the empty tab, and PB1 would read another \
         pane than the spec's empty tab."
    );
    assert_eq!(
        read2.as_deref(),
        Some("1"),
        "{SMOKE}: precondition: R2 must be 1, the new tab's buffer a preview's after \
         `:WolfPreview`; without it PB3 and PB5 read no preview."
    );

    let selects = |k: usize, mode: usize, name: &str, causes: &str| {
        assert_eq!(
            looks[k].look,
            Look::Selected(mode),
            "{SMOKE}: Q{k} must show {name} selected, toggle {mode}; its toggles read {:?}, \
             {:?}. {causes} Capture kept at {}.",
            looks[k].colours,
            looks[k].look,
            shots[k].display()
        );
    };

    // --- PB1: the new tab selects Edit ----------------------------------------------
    selects(
        1,
        0,
        "Edit",
        "NoneSelected means no group is drawn, or the group still shows tab 1's terminal: it is \
         not set from the new tab once it is selected.",
    );

    // --- PB2: tab 1's terminal disables the group -------------------------------------
    let unselected = looks[1]
        .unselected()
        .expect("PB1 established that Q1 selects a toggle");
    assert!(
        looks[0].look == Look::NoneSelected && looks[0].colours[0] != unselected,
        "{SMOKE}: PB2: over tab 1's terminal the group must be disabled: Q0's toggles {:?} must \
         match and differ from Q1's unselected colour {unselected:?}. A selected toggle means a \
         terminal pane is read as a document; all three at the unselected colour mean the group \
         is enabled with nothing selected. Capture kept at {}.",
        looks[0].colours,
        shots[0].display()
    );

    // --- PB3: the new tab's preview -----------------------------------------------------
    selects(
        2,
        2,
        "Preview",
        "With R2 1, the group does not follow the tab's pane.",
    );

    // --- PB4: tab 1 selected again --------------------------------------------------------
    assert_eq!(
        looks[3].colours,
        looks[0].colours,
        "{SMOKE}: PB4: with tab 1 selected again the group must read as it did over its \
         terminal at launch; Q3 reads {:?}. Preview selected means the group kept tab 2's \
         kind when tab 1 came to the front. Capture kept at {}.",
        looks[3].look,
        shots[3].display()
    );

    // --- PB5: tab 2 selected again --------------------------------------------------------
    selects(
        4,
        2,
        "Preview",
        "NoneSelected means the group kept tab 1's terminal when tab 2 came to the front.",
    );
}

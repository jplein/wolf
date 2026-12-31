//! Table-driven tests for the pure half of `wolf_gnome::pane_mode_ui`: what the header bar's
//! pane mode group shows of the active pane, which mode a click on a toggle switches to, which
//! toggle a pointer `x` falls on, the toggles' titles, commands and icon names, and where the
//! icons are found.
//!
//! Pure: no display, no Neovim and no compositor. PS1 to PS8 are the cases of
//! `crates/wolf-macos/Tests/WolfKeyMapTests/PaneModeToolbarSeamTests.swift`, in one vocabulary
//! and with its ids, as `specs/window-toolbar.md` has the group on both front-ends. Every
//! expected value is written out by hand, never computed by the function under test. Whether
//! the window wires the answers up is the smokes' question, in
//! `smoke_headless/pane_mode_toggles.rs`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use wolf_core::Command;
use wolf_gnome::pane_mode_ui::{
    command, icon_name, icons_dir, mode_at_segment, reading, segment_at, segment_of, switch_target,
    title, PaneMode, Reading, Reads, MODES,
};

/// A generation the snapshot holds through a whole reading.
const SETTLED: u64 = 7;

/// The group's width in every `segment_at` case: three toggles of 38 px, so each boundary is a
/// whole pixel and the cases either side of it are unambiguous.
const WIDTH: f64 = 114.0;

/// `INSTALLED_ICONS_RELATIVE` re-typed, so that a change to the constant fails PG2 instead of
/// moving the expectation with it: `flake.nix` installs the icons at this path from `bin/`.
const EXPECT_INSTALLED_RELATIVE: &str = "../share/wolf/icons";

/// The executable's directory in PG2's installed case.
const EXE_DIR: &str = "/nix/store/x/bin";

/// The checkout's icon directory PG2 hands `icons_dir`, unlike any installed path.
const CHECKOUT: &str = "/home/dev/checkout/resources/icons/toolbar";

/// Every combination of the reads, a bit each, as the Swift test's `allReads`.
fn all_reads() -> Vec<Reads> {
    (0..1u32 << 7)
        .map(|bits| {
            let bit = |index: u32| bits & (1 << index) != 0;
            Reads {
                has_pane: bit(0),
                drawer: bit(1),
                terminal: bit(2),
                preview: bit(3),
                edits_in_place: bit(4),
                current_is_panes: bit(5),
                markdown: bit(6),
            }
        })
        .collect()
}

/// The reads of an edit pane whose window is Neovim's current buffer.
fn edit_pane(in_place: bool, markdown: bool) -> Reads {
    Reads {
        has_pane: true,
        drawer: false,
        terminal: false,
        preview: false,
        edits_in_place: in_place,
        current_is_panes: true,
        markdown,
    }
}

/// `reads` with no pane, the drawer's or a terminal's turned on by `kind`.
fn turning(kind: &str, reads: Reads) -> Reads {
    let mut out = reads;
    match kind {
        "no pane" => out.has_pane = false,
        "the drawer" => out.drawer = true,
        _ => out.terminal = true,
    }
    out
}

/// PS1. The kinds of pane a person meets: a Markdown file selects its pane's kind, and a
/// terminal, the drawer, another file and a tab with no pane disable the group.
#[test]
fn each_kind_of_pane_selects_its_toggle_or_disables_the_group() {
    let mut preview = edit_pane(false, false);
    preview.preview = true;
    preview.current_is_panes = false;
    let rows: [(&str, Reads, Reading); 8] = [
        (
            "a plain pane on Markdown",
            edit_pane(false, true),
            Reading::Mode(Some(PaneMode::Edit)),
        ),
        (
            "a pane in place on Markdown",
            edit_pane(true, true),
            Reading::Mode(Some(PaneMode::EditInPlace)),
        ),
        ("a preview", preview, Reading::Mode(Some(PaneMode::Preview))),
        (
            "a plain pane on another file",
            edit_pane(false, false),
            Reading::Mode(None),
        ),
        (
            "a pane in place on another file",
            edit_pane(true, false),
            Reading::Mode(None),
        ),
        (
            "a terminal pane",
            turning("a terminal", edit_pane(false, false)),
            Reading::Mode(None),
        ),
        (
            "the drawer",
            turning("the drawer", edit_pane(false, false)),
            Reading::Mode(None),
        ),
        (
            "a tab with no pane",
            turning("no pane", edit_pane(false, false)),
            Reading::Mode(None),
        ),
    ];
    for (pane, reads, expected) in rows {
        assert_eq!(
            reading(reads, SETTLED, SETTLED),
            expected,
            "over {pane} ({reads:?}) the group must read {expected:?}. Mode(None) over a \
             Markdown pane means the group stays disabled where it should select; a mode over \
             another file, a terminal, the drawer or no pane means it offers a switch the pane \
             cannot take; Edit and Edit in Place swapped means the pane's mode is read the \
             wrong way round; Hold means the reads are taken for a moment in flight"
        );
    }
}

/// PS2. With no pane, the drawer or a terminal the group is disabled whatever else it reads.
#[test]
fn no_pane_the_drawer_and_a_terminal_disable_the_group_over_every_read() {
    for kind in ["no pane", "the drawer", "a terminal"] {
        for reads in all_reads() {
            let turned = turning(kind, reads);
            assert_eq!(
                reading(turned, SETTLED, SETTLED),
                Reading::Mode(None),
                "{kind} must disable the group whatever else it reads: {turned:?}. Preview \
                 means a preview read wins over {kind}; Edit or Edit in Place means {kind} is \
                 not read at all; Hold means it is read after the current-buffer check"
            );
        }
    }
}

/// PS3. Over a pane, a window that shows a preview selects Preview, whatever Neovim's current
/// buffer and the pane's mode read, since the preview read and the layout come from one sync.
#[test]
fn a_preview_window_selects_preview_over_every_read() {
    for mut reads in all_reads()
        .into_iter()
        .filter(|r| r.has_pane && !r.drawer && !r.terminal)
    {
        reads.preview = true;
        assert_eq!(
            reading(reads, SETTLED, SETTLED),
            Reading::Mode(Some(PaneMode::Preview)),
            "a preview window must select Preview whatever else it reads: {reads:?}. Edit in \
             Place means the layout's in-place flag is read before the preview; Hold or None \
             means the current-buffer or Markdown read, which a preview's scratch buffer fails, \
             is checked before the preview"
        );
    }
}

/// PS4. An edit pane whose window Neovim's current buffer is not holds the group, whatever its
/// Markdown and its mode read, since that buffer's `filetype` is another window's.
#[test]
fn an_edit_pane_holds_while_neovims_current_buffer_is_another_windows() {
    for in_place in [false, true] {
        for markdown in [false, true] {
            let mut reads = edit_pane(in_place, markdown);
            reads.current_is_panes = false;
            assert_eq!(
                reading(reads, SETTLED, SETTLED),
                Reading::Hold,
                "an edit pane in place {in_place} on Markdown {markdown} whose window Neovim's \
                 current buffer is not must hold the group: a mode or None here is read from \
                 another window's buffer"
            );
        }
    }
}

/// PS5. A snapshot that moved while the group read the pane holds it, over every read.
#[test]
fn a_moved_generation_holds_the_group_over_every_read() {
    for reads in all_reads() {
        assert_eq!(
            reading(reads, SETTLED, SETTLED + 1),
            Reading::Hold,
            "a generation that moved from {SETTLED} to {} must hold the group, since the layout \
             then lags the snapshot: {reads:?}. Any Mode means the generations are not compared",
            SETTLED + 1
        );
    }
}

/// PS6. A click switches to the clicked toggle's mode, but for the selected toggle, an index
/// out of range and a group that shows no mode, which switch nothing.
#[test]
fn a_click_switches_to_another_toggles_mode_only() {
    use PaneMode::{Edit, EditInPlace, Preview};
    let rows: [(i64, Option<PaneMode>, Option<PaneMode>); 20] = [
        (-1, None, None),
        (0, None, None),
        (1, None, None),
        (2, None, None),
        (3, None, None),
        (-1, Some(Edit), None),
        (0, Some(Edit), None),
        (1, Some(Edit), Some(EditInPlace)),
        (2, Some(Edit), Some(Preview)),
        (3, Some(Edit), None),
        (-1, Some(EditInPlace), None),
        (0, Some(EditInPlace), Some(Edit)),
        (1, Some(EditInPlace), None),
        (2, Some(EditInPlace), Some(Preview)),
        (3, Some(EditInPlace), None),
        (-1, Some(Preview), None),
        (0, Some(Preview), Some(Edit)),
        (1, Some(Preview), Some(EditInPlace)),
        (2, Some(Preview), None),
        (3, Some(Preview), None),
    ];
    for (segment, shown, expected) in rows {
        assert_eq!(
            switch_target(segment, shown),
            expected,
            "a click on toggle {segment} while the group shows {shown:?} must switch to \
             {expected:?}. A mode where None is expected means a click on the selected toggle \
             runs its command again, a click outside the group runs one, or a disabled group \
             switches the pane; None where a mode is expected means a switch is lost"
        );
    }
}

/// PS7. The toggles run Edit, Edit in Place, Preview, and map back, with no mode out of range.
#[test]
fn toggles_map_to_modes_in_header_bar_order() {
    assert_eq!(
        MODES,
        [PaneMode::Edit, PaneMode::EditInPlace, PaneMode::Preview],
        "the toggles' order, left to right, must be Edit, Edit in Place, Preview, as the spec \
         and the macOS control have it"
    );
    for (mode, index) in [
        (PaneMode::Edit, 0usize),
        (PaneMode::EditInPlace, 1),
        (PaneMode::Preview, 2),
    ] {
        assert_eq!(
            segment_of(mode),
            index,
            "{mode:?}'s toggle must be toggle {index}, counting from the left"
        );
        let segment = i64::try_from(index).expect("a toggle index fits an i64");
        assert_eq!(
            mode_at_segment(segment),
            Some(mode),
            "toggle {segment} must be {mode:?}: a click there switches to another mode otherwise"
        );
    }
    assert_eq!(
        mode_at_segment(-1),
        None,
        "toggle -1, a click outside the group, must be no mode; a mode means a click beside the \
         group switches the pane"
    );
    assert_eq!(
        mode_at_segment(3),
        None,
        "toggle 3, past the last, must be no mode"
    );
}

/// PS8. The titles and commands are the command registry's, and the icon names those of the
/// symbolic files of `resources/icons/toolbar/`. GNOME's header bar has no identifier to test.
#[test]
fn titles_commands_and_icon_names() {
    for (mode, expected_title, expected_command, expected_icon) in [
        (
            PaneMode::Edit,
            "Edit",
            Command::Edit,
            "pane-mode-edit-symbolic",
        ),
        (
            PaneMode::EditInPlace,
            "Edit in Place",
            Command::EditInPlace,
            "pane-mode-edit-in-place-symbolic",
        ),
        (
            PaneMode::Preview,
            "Preview",
            Command::Preview,
            "pane-mode-preview-symbolic",
        ),
    ] {
        assert_eq!(
            command(mode),
            expected_command,
            "{mode:?}'s toggle must run {expected_command:?}, the command its Ex command and \
             palette row run"
        );
        assert_eq!(
            title(mode),
            expected_title,
            "{mode:?}'s tooltip must be its command's registry title {expected_title:?}"
        );
        assert_eq!(
            icon_name(mode),
            expected_icon,
            "{mode:?}'s icon must be {expected_icon:?}, its symbolic file's name: a name without \
             `-symbolic` is drawn in the file's own fill, and another name finds no file"
        );
    }
}

/// PG1. A pointer's `x` falls on the toggle of its third, counted from the right in a
/// right-to-left group, and outside the group on none.
#[test]
fn a_pointers_x_falls_on_the_toggle_of_its_third() {
    for (x, rtl, expected) in [
        (0.0, false, 0),
        (37.5, false, 0),
        (38.0, false, 1),
        (75.5, false, 1),
        (76.0, false, 2),
        (113.0, false, 2),
        (114.0, false, -1),
        (-0.5, false, -1),
        (0.0, true, 2),
        (38.0, true, 1),
        (76.0, true, 0),
        (113.0, true, 0),
    ] {
        assert_eq!(
            segment_at(x, WIDTH, rtl),
            expected,
            "x = {x} in a {WIDTH} px group, right to left {rtl}, must fall on toggle \
             {expected}: each toggle takes a third, 38 px. A neighbour near 38 or 76 means a \
             boundary is off; a toggle at 114 or -0.5 means a click beside the group reaches \
             one; the left-to-right answer right to left means `rtl` is ignored"
        );
    }
}

/// PG2. The icons are beside the executable once installed, at the unnormalized join, and in
/// the checkout otherwise.
#[test]
fn the_icons_are_beside_the_executable_once_installed_else_in_the_checkout() {
    let installed = Path::new(EXE_DIR).join(EXPECT_INSTALLED_RELATIVE);
    let checkout = PathBuf::from(CHECKOUT);

    let asked: RefCell<Vec<PathBuf>> = RefCell::default();
    let found = icons_dir(
        Some(Path::new(EXE_DIR)),
        |path| {
            asked.borrow_mut().push(path.to_path_buf());
            path == installed
        },
        &checkout,
    );
    assert_eq!(
        found,
        installed,
        "with an installed directory at {}, the icons must be taken from there, unnormalized. \
         The checkout means the installed directory is not looked for, or is looked for at \
         another path; a normalized path means the join is not the one `flake.nix` installs at",
        installed.display()
    );
    assert_eq!(
        asked.borrow().as_slice(),
        std::slice::from_ref(&installed),
        "the resolver must ask about the installed directory alone, as joined"
    );

    let absent = icons_dir(Some(Path::new(EXE_DIR)), |_| false, &checkout);
    assert_eq!(
        absent, checkout,
        "with no installed directory, the icons must be taken from the checkout. The installed \
         path means it is taken without looking whether it is there"
    );

    let no_exe = icons_dir(None, |_| true, &checkout);
    assert_eq!(
        no_exe, checkout,
        "with no executable directory, the icons must be taken from the checkout"
    );
}

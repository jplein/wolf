//! Tests of Toggle Edit in Place through the function the GTK dispatch runs,
//! `wolf_gnome::pane_view::toggle_edit_in_place`, over a tab's core served inside the app, against
//! a real Neovim: with an edit pane active it flips the pane's mode and sets the setting to it with
//! no toast, and with a preview pane active it flips the setting and says what it became in the
//! toast (`specs/pane-model.md#toggle-edit-in-place`).
//!
//! Both cases read the setting from the binary's hermetic `wolf.sqlite`, which the server's core
//! reads too, so each holds [`hold_setting`]'s lock for its whole run and writes the setting it
//! starts from before its core starts. No display and no compositor: the function takes the tab's
//! core cell, not a widget. Requires `WOLF_NVIM_BIN`, which `common::config_in` panics without.

mod common;

use std::path::PathBuf;

use wolf_core::{EditMode, InputEvent, EDIT_IN_PLACE_OFF_TOAST, EDIT_IN_PLACE_ON_TOAST};
use wolf_gnome::pane_view::toggle_edit_in_place;
use wolf_gnome::tab_core::TabCore;

use common::{close_tab, hold_setting, poll_core, settings, start_tab, unique_temp_dir};

/// The Markdown file the preview case writes into its core's working directory and previews.
const DOC: &str = "doc.md";

/// What the edit pane case echoes after its toggle, so that a toast the toggle queued before it
/// has shown by the time this does. Premise, measured on the pinned Neovim: two echoes sent one
/// after the other both stay in the toast, the later one beside the earlier, not over it.
const MARKER: &str = "edit in place marker";

/// The toast's lines, each its chunks' text, joined with `\n`.
fn toast_text(core: &TabCore) -> String {
    core.read_snapshot()
        .toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|chunk| chunk.text.as_str()).collect())
        .collect::<Vec<String>>()
        .join("\n")
}

/// The mode of the layout's active pane, `None` when it has none or no pane is active.
fn active_mode(core: &TabCore) -> Option<EditMode> {
    let layout = core.pane_layout();
    layout
        .active
        .and_then(|active| layout.pane(active))
        .and_then(|pane| pane.edit_mode)
}

/// TE6. With the setting off and the first pane, an edit pane, active, the toggle turns that pane
/// to editing in place and the setting on, and shows no toast.
#[test]
fn the_toggle_on_an_edit_pane_flips_it_and_the_setting_with_no_toast() {
    let _setting = hold_setting();
    settings().set_edit_in_place(false);
    let (cell, waiter) = start_tab(unique_temp_dir("wolf-gnome-edit-in-place"));
    let before = poll_core(&cell, &waiter, active_mode, |mode| mode.is_some());
    assert_eq!(
        before,
        Some(EditMode::Plain),
        "premise: with the setting off, the first pane must take the plain mode"
    );

    toggle_edit_in_place(&cell);

    let after = {
        let core = cell.borrow();
        active_mode(core.as_ref().expect("the case's core was taken out"))
    };
    assert_eq!(
        after,
        Some(EditMode::InPlace),
        "the toggle over a plain edit pane must turn it to editing in place; Plain means it did \
         not reach the pane, None that the pane lost its mode"
    );
    assert!(
        settings().edit_in_place(),
        "the toggle over an edit pane must set the setting to the pane's mode after the flip, on; \
         off means it left the setting alone"
    );

    if let Some(core) = cell.borrow().as_ref() {
        core.echo_error(MARKER);
    }
    let toast = poll_core(&cell, &waiter, toast_text, |text| text.contains(MARKER));
    assert!(
        toast.contains(MARKER),
        "premise: the marker echoed after the toggle must show in the toast; it reads {toast:?}"
    );
    for text in [EDIT_IN_PLACE_ON_TOAST, EDIT_IN_PLACE_OFF_TOAST] {
        assert!(
            !toast.contains(text),
            "with an edit pane active the toggle must show no toast, but the toast holds \
             {text:?}: {toast:?}"
        );
    }
    close_tab(&cell);
}

/// TE7. With a preview pane active, the toggle flips the setting and says what it became in the
/// toast, on and then off.
#[test]
fn the_toggle_on_a_preview_flips_the_setting_and_says_so_in_the_toast() {
    let _setting = hold_setting();
    settings().set_edit_in_place(false);
    let cwd = unique_temp_dir("wolf-gnome-edit-in-place");
    std::fs::write(cwd.join(DOC), "# Doc\n\nA paragraph.\n").expect("failed to write doc.md");
    let (cell, waiter) = start_tab(cwd);
    if let Some(core) = cell.borrow().as_ref() {
        core.send_input(InputEvent::Open {
            path: PathBuf::from(DOC),
        });
    }
    let current = poll_core(
        &cell,
        &waiter,
        |core| core.read_snapshot().current_file.clone(),
        |file| file.as_ref().is_some_and(|f| f.ends_with(DOC)),
    );
    assert!(
        current.as_ref().is_some_and(|f| f.ends_with(DOC)),
        "premise: opening {DOC} must make it the current file; it is {current:?}"
    );
    let preview = {
        let core = cell.borrow();
        core.as_ref()
            .expect("the case's core was taken out")
            .open_preview()
    };
    assert!(
        preview > 0,
        "premise: open_preview on {DOC} previews it, but it answered {preview}"
    );
    let previewing = poll_core(
        &cell,
        &waiter,
        |core| {
            let layout = core.pane_layout();
            let active = layout.active.and_then(|active| layout.pane(active));
            active.is_some_and(|pane| core.read_snapshot().previews.contains_key(&pane.win))
        },
        |previewing| *previewing,
    );
    assert!(
        previewing,
        "premise: the active pane's window must show the preview before the toggle"
    );

    for (on, toast) in [
        (true, EDIT_IN_PLACE_ON_TOAST),
        (false, EDIT_IN_PLACE_OFF_TOAST),
    ] {
        toggle_edit_in_place(&cell);
        assert_eq!(
            settings().edit_in_place(),
            on,
            "with a preview pane active the toggle must flip the setting to {on}"
        );
        let seen = poll_core(&cell, &waiter, toast_text, |text| text.contains(toast));
        assert!(
            seen.contains(toast),
            "after the toggle turned the setting {on}, the toast must say {toast:?}; it reads \
             {seen:?}. An empty toast means the toggle showed none, the other text that it named \
             the setting before the flip"
        );
    }
    close_tab(&cell);
}

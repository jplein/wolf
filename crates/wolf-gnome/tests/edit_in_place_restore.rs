//! Test of the hand-off of a saved tab to a tab's core at the launch restore,
//! `wolf_gnome::pane_view::restore_saved_tab`, over a tab's core served inside the app, against a
//! real Neovim: the tab goes to core as saved, so an edit pane whose file is missing restores in
//! the mode it was saved in, whatever the setting (`specs/pane-model.md#restoring-a-saved-tab`).
//!
//! The case reads the setting from the binary's hermetic `wolf.sqlite`, which the server's core
//! reads too, so it holds [`hold_setting`]'s lock for its whole run and writes the setting before
//! its core starts. No display and no compositor: the function takes the tab's core cell, not a
//! widget. Requires `WOLF_NVIM_BIN`, which `common::config_in` panics without.

mod common;

use std::path::Path;

use wolf_core::app_state::{Layout, Node, Pane, PaneOrientation, TabContent};
use wolf_core::{EditMode, PaneLayout, RestorePhase};
use wolf_gnome::pane_view::restore_saved_tab;

use common::{close_tab, hold_setting, poll_core, settings, start_tab, unique_temp_dir};

/// The modes of the layout's leaves, depth-first.
fn leaf_modes(layout: &PaneLayout) -> Vec<Option<EditMode>> {
    layout
        .leaves()
        .iter()
        .map(|&p| layout.pane(p).and_then(|pane| pane.edit_mode))
        .collect()
}

/// A saved edit pane on `path`, in place when `in_place`.
fn edit(path: &Path, in_place: bool) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_str().expect("a UTF-8 temp path").to_owned(),
        cursor: None,
        top_line: None,
        in_place,
        theme: wolf_core::PreviewTheme::Traditional,
    })
}

/// G1. With the setting off, a saved tab whose in-place edit pane's file is missing restores
/// that pane in place beside a plain one, so the tab reached core as saved.
#[test]
fn a_restore_hands_core_the_saved_tab() {
    let _setting = hold_setting();
    settings().set_edit_in_place(false);
    let cwd = std::fs::canonicalize(unique_temp_dir("wolf-gnome-edit-in-place-restore"))
        .expect("failed to canonicalize the cwd");
    let (gone, a) = (cwd.join("gone.md"), cwd.join("a.md"));
    std::fs::write(&a, "# a.md\n").expect("failed to write a.md");
    assert!(
        !gone.exists(),
        "premise: {} must not exist, so the restore finds it missing",
        gone.display()
    );
    let (cell, waiter) = start_tab(cwd);
    let first = poll_core(
        &cell,
        &waiter,
        |core| {
            let layout = core.pane_layout();
            layout
                .active
                .and_then(|active| layout.pane(active))
                .and_then(|pane| pane.edit_mode)
        },
        Option::is_some,
    );
    assert_eq!(
        first,
        Some(EditMode::Plain),
        "premise: with the setting off, the first pane must take the plain mode"
    );

    let saved = TabContent {
        root: Some(Node::Layout(Layout {
            orientation: PaneOrientation::Vertical,
            weights: vec![0.5, 0.5],
            children: vec![edit(&gone, true), edit(&a, false)],
        })),
        ..TabContent::default()
    };
    restore_saved_tab(&cell, &saved);

    let layout = poll_core(
        &cell,
        &waiter,
        |core| core.pane_layout(),
        |l| {
            matches!(l.restore, RestorePhase::Restored | RestorePhase::Failed)
                && leaf_modes(l).iter().all(Option::is_some)
        },
    );
    assert_eq!(
        (layout.restore, layout.leaves().len()),
        (RestorePhase::Restored, 2),
        "premise: the restore must end Restored with two leaves; read the phase and the leaf \
         count of {layout:?}"
    );
    let modes = leaf_modes(&layout);
    assert_eq!(
        modes,
        [Some(EditMode::InPlace), Some(EditMode::Plain)],
        "under the setting off, the empty pane put where the in-place gone.md is missing must \
         keep InPlace, and a.md restore Plain; read each leaf's mode, depth-first"
    );
    close_tab(&cell);
}

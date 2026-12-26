//! Integration test of Toggle Edit in Place and its checkmark across the bridge,
//! `WolfCoreHandle::toggle_edit_in_place` and `is_edit_in_place_active`, against a real, hermetic
//! Neovim: with the edit-in-place setting on, the first pane edits in place and the checkmark is
//! checked, the toggle turns the pane plain and the setting off, and once the core is shut down
//! the checkmark answers `false` and the toggle does nothing.
//!
//! The case writes the setting into the binary's hermetic `wolf.sqlite` before its core starts,
//! so it is the binary's only `#[test]`.

mod common;

use common::{poll, start_attached};
use wolf_core::SettingsStore;

/// X1: the checkmark crosses the bridge, and is `false` once the core is gone. TE5: the toggle
/// crosses it too, and does nothing once the core is gone.
#[test]
fn the_checkmark_crosses_the_bridge() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let state_dir = wolf_core::state_dir().expect("state_dir() resolves once the funnel set it");
    SettingsStore::open(&state_dir).set_edit_in_place(true);

    let cwd = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(cwd.path());
    poll(
        "is_edit_in_place_active() to be true with the setting on, once the first pane binds",
        || {
            handle.sync_panes();
            handle.is_edit_in_place_active()
        },
    );

    handle.toggle_edit_in_place();
    assert!(
        !handle.is_edit_in_place_active(),
        "toggle_edit_in_place() over the first pane, which edits in place, must turn it plain, so \
         the checkmark reads false; true means the toggle did not reach core's pane model"
    );
    assert!(
        !SettingsStore::open(&state_dir).edit_in_place(),
        "toggle_edit_in_place() over an edit pane must set the setting to its mode after the \
         flip, off; on means the toggle left the setting alone"
    );

    handle.shutdown();
    assert!(
        !handle.is_edit_in_place_active(),
        "after shutdown is_edit_in_place_active() must be the neutral false; it was true"
    );
    handle.toggle_edit_in_place();
    assert!(
        !SettingsStore::open(&state_dir).edit_in_place(),
        "after shutdown toggle_edit_in_place() must do nothing; the setting turned on"
    );
}

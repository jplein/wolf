//! Integration test of the Toggle Edit in Place checkmark across the bridge,
//! `WolfCoreHandle::is_edit_in_place_active`, against a real, hermetic Neovim: with the
//! edit-in-place setting on, the first pane edits in place and the checkmark is checked, and once
//! the core is shut down it answers `false`.
//!
//! The case writes the setting into the binary's hermetic `wolf.sqlite` before its core starts,
//! so it is the binary's only `#[test]`.

mod common;

use common::{poll, start_attached};
use wolf_core::SettingsStore;

/// X1: the checkmark crosses the bridge, and is `false` once the core is gone.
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

    handle.shutdown();
    assert!(
        !handle.is_edit_in_place_active(),
        "after shutdown is_edit_in_place_active() must be the neutral false; it was true"
    );
}

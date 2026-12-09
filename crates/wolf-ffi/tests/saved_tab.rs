//! Real-nvim integration test of a core's tab committed through the `wolf_ffi_app_state_*`
//! builder: a window naming the core's tab by the ID `assign_tab_id` gave it, through
//! `wolf_ffi_app_state_add_core_tab`, is written with the tab that core captures, read back
//! through `wolf_ffi_app_state_window_state`.
//!
//! ## What this asserts
//!
//! The written window's one tab has the core's canonical cwd as its directory and a lone edit
//! pane as its root, which only the core's capture supplies: the builder hands it no directory
//! and no pane. The handle then reports a saved tab.
//!
//! The tab is given a saved ID in uppercase, as a restore hands it, and `assign_tab_id` returns
//! it lowercase. The written window carries the ID it was added with, and its tab that ID.
//!
//! The window is committed once, before the core has synced its panes, so the tab is written
//! when the core posts it, with no second commit.
//!
//! ## One `#[test]`
//!
//! The flow lives in one `#[test]`: it sets the process-global `WOLF_STATE_DIR` before the
//! process-wide app-state store first opens, so a second test in this binary would race both.

mod common;

use common::{canonicalize, poll_until, start_attached};
use wolf_ffi::{
    wolf_ffi_app_state_add_core_tab, wolf_ffi_app_state_add_window, wolf_ffi_app_state_begin,
    wolf_ffi_app_state_commit, wolf_ffi_app_state_flush, wolf_ffi_app_state_push_recency,
    wolf_ffi_app_state_window_state,
};

// `pane_kind`, mirroring the bridge's private table.
const EDIT: u8 = 0;

/// The saved geometry of the one window the commit submits.
const WIN_FRAME: (f64, f64, f64, f64) = (100.0, 200.0, 800.0, 600.0);

/// The saved ID the core's tab is restored with, uppercase, as a parse accepts it.
const SAVED_TAB_ID: &str = "5E8D7C6B-4A39-4281-9F0E-1D2C3B4A5968";

/// The ID the one window is added with.
const WINDOW_ID: &str = "9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d";

/// The first written window's first tab as `(directory, root is a pane, root's pane kind)`, or
/// `None` when no window or no tab was written.
fn first_tab() -> Option<(String, bool, u8)> {
    let windows = wolf_ffi_app_state_window_state().windows();
    let tabs = windows.first()?.tabs();
    let tab = tabs.first()?;
    let root = tab.root();
    Some((
        tab.directory(),
        tab.has_root() && root.is_pane(),
        root.kind(),
    ))
}

#[test]
fn a_core_tab_commits_through_the_bridge() {
    let Some(_) = common::nvim_bin_or_skip() else {
        return;
    };

    // A private, empty state dir, so the read-back can only see this test's commit. Safe to set
    // because this binary has exactly one test, and before the app-state store first opens.
    let state_dir = tempfile::tempdir().expect("failed to create temp state dir");
    std::env::set_var("WOLF_STATE_DIR", state_dir.path());

    let cwd = tempfile::tempdir().expect("failed to create temp cwd directory");
    let canonical_cwd = canonicalize(&cwd.path().to_string_lossy())
        .to_string_lossy()
        .into_owned();
    let handle = start_attached(cwd.path());
    let id = handle.assign_tab_id(SAVED_TAB_ID.to_owned());
    assert_eq!(
        id,
        SAVED_TAB_ID.to_lowercase(),
        "assign_tab_id on a live handle must give the tab the saved ID it was handed, lowercase. \
         A fresh ID means the saved one is ignored, so a restored tab's WOLF_TAB_ID would not \
         name it; \"\" means the handle took itself for shut down"
    );

    wolf_ffi_app_state_begin();
    wolf_ffi_app_state_add_window(
        WINDOW_ID.to_owned(),
        true,
        WIN_FRAME.0,
        WIN_FRAME.1,
        WIN_FRAME.2,
        WIN_FRAME.3,
        0,
    );
    wolf_ffi_app_state_add_core_tab(id.clone());
    wolf_ffi_app_state_push_recency(0);
    wolf_ffi_app_state_commit();

    poll_until(
        &format!(
            "the committed window to be written with the core's tab: directory {canonical_cwd} \
             and a lone edit pane ({EDIT}). None means no window was written, so the core posted \
             nothing to the store the bridge commits to; a directory of \"\" means the core tab \
             was committed as a saved tab of its own"
        ),
        || {
            handle.sync_panes();
            assert!(
                wolf_ffi_app_state_flush(),
                "premise: the window state's write must be attempted within the flush timeout"
            );
            first_tab()
        },
        |tab| {
            tab.as_ref().is_some_and(|(directory, is_pane, kind)| {
                *directory == canonical_cwd && *is_pane && *kind == EDIT
            })
        },
    );
    assert!(
        handle.has_saved_tab(),
        "once its tab is written, the handle must report a saved tab"
    );
    let windows = wolf_ffi_app_state_window_state().windows();
    let written: Vec<(String, Vec<String>)> = windows
        .iter()
        .map(|w| (w.id(), w.tabs().iter().map(|t| t.id()).collect()))
        .collect();
    assert_eq!(
        written,
        vec![(WINDOW_ID.to_owned(), vec![id.clone()])],
        "the written window must carry the ID it was added with, and its tab the ID \
         assign_tab_id gave the core, as (window, [tabs]). Another window ID means the builder \
         drops the window's ID; another tab ID that the core's tab is not written under its ID"
    );

    handle.shutdown();
    std::env::remove_var("WOLF_STATE_DIR");
    drop(state_dir);
}

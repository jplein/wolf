//! Headless test of the `wolf-ffi` application-state surface that macOS builds its snapshot
//! through: the `wolf_ffi_app_state_*` builder, the submit with tab recency, and the two
//! readers, `wolf_ffi_app_state_window_state` for launch and
//! `wolf_ffi_app_state_project_state` for Open Folder.
//!
//! It drives the builder over the process-wide app-state store, which opens `wolf.sqlite` in
//! `WOLF_STATE_DIR`, and reads every value back through the accessors, each window's and whole
//! tab's ID included. The project state read picks its tab by `specs/application-state.md` §4's
//! rule, so the recency the builder submits decides which of two tabs in one directory is read
//! back.
//!
//! A second submit then pins a window's `minimized` flag, set on the last window only, and
//! `FfiAppTab::restored`, which applies §5's restore rules to a read-back tab: an edit pane on a
//! missing file becomes an empty edit pane, and a zoom on it is dropped. The saved tab itself
//! keeps both, since only the restore checks files.
//!
//! One `#[test]`: it sets the process-global `WOLF_STATE_DIR` before the store opens, and the
//! store is a process-wide `OnceLock`, so a second test could race it or find it opened
//! elsewhere. The discriminants are local constants mirroring the bridge's private tables.

use wolf_ffi::{
    wolf_ffi_app_state_add_tab, wolf_ffi_app_state_add_window, wolf_ffi_app_state_begin,
    wolf_ffi_app_state_commit, wolf_ffi_app_state_commit_root, wolf_ffi_app_state_flush,
    wolf_ffi_app_state_pane_cursor, wolf_ffi_app_state_pane_in_place,
    wolf_ffi_app_state_pane_scroll, wolf_ffi_app_state_project_state,
    wolf_ffi_app_state_push_layout, wolf_ffi_app_state_push_pane, wolf_ffi_app_state_push_recency,
    wolf_ffi_app_state_tab_drawer, wolf_ffi_app_state_tab_sidebar,
    wolf_ffi_app_state_window_minimized, wolf_ffi_app_state_window_state,
};

// `pane_kind`
const EDIT: u8 = 0;
const PREVIEW: u8 = 1;
const TERMINAL: u8 = 2;
// `pane_ref`
const REF_NONE: u8 = 0;
const REF_PANE: u8 = 1;
const REF_DRAWER: u8 = 2;
// `sidebar_mode`
const MODE_UNSET: u8 = 0;
const MODE_SEARCH: u8 = 2;
// `tristate`
const UNSET: u8 = 0;
const OFF: u8 = 1;
const ON: u8 = 2;
// `orientation`
const VERTICAL: u8 = 1;

/// Window 0's frame, every field distinct from window 1's.
const W0: (f64, f64, f64, f64) = (100.0, 200.0, 1400.0, 900.0);
/// Window 1's frame; its position is passed but marked unknown, so it must read back as 0.
const W1: (f64, f64, f64, f64) = (55.0, 66.0, 1024.0, 768.0);

/// The IDs the first commit adds its windows and tabs with, each distinct.
const W0_ID: &str = "0f1e2d3c-4b5a-4987-8a6b-5c4d3e2f1a00";
const W1_ID: &str = "1f2e3d4c-5b6a-4798-9a8b-7c6d5e4f3a11";
const TAB_IDS: [&str; 4] = [
    "a0b1c2d3-e4f5-4061-8728-394a5b6c7d80",
    "b1c2d3e4-f5a6-4172-9839-4a5b6c7d8e91",
    "c2d3e4f5-a6b7-4283-a94a-5b6c7d8e9fa2",
    "d3e4f5a6-b7c8-4394-ba5b-6c7d8e9fa0b3",
];

const D1: &str = "/ffi/first";
const D3: &str = "/ffi/third";
const D1_FILE: &str = "/ffi/first/README.md";
const D3_RECENT_FILE: &str = "/ffi/third/notes.md";

#[test]
fn the_app_state_builder_round_trips_through_the_shared_store() {
    let state_dir = tempfile::tempdir().expect("failed to create the state tempdir");
    std::env::set_var("WOLF_STATE_DIR", state_dir.path());

    assert!(
        wolf_ffi_app_state_window_state().windows().is_empty(),
        "premise: a fresh state dir has no saved window state"
    );

    wolf_ffi_app_state_begin();
    wolf_ffi_app_state_add_window(W0_ID.to_owned(), true, W0.0, W0.1, W0.2, W0.3, 0);

    // Tab 0, D1: a vertical layout of an edit pane and a preview pane, sidebar and drawer set.
    wolf_ffi_app_state_add_tab(
        TAB_IDS[0].to_owned(),
        D1.to_owned(),
        true,
        REF_PANE,
        1,
        REF_NONE,
        0,
    );
    wolf_ffi_app_state_tab_sidebar(MODE_SEARCH, "TODO".to_owned(), true, false, true);
    wolf_ffi_app_state_tab_drawer(true, 0.375);
    wolf_ffi_app_state_push_pane(EDIT, D1_FILE.to_owned(), 0.625);
    wolf_ffi_app_state_pane_cursor(12, 4, 7);
    wolf_ffi_app_state_pane_in_place();
    wolf_ffi_app_state_push_pane(PREVIEW, D1_FILE.to_owned(), 0.375);
    wolf_ffi_app_state_pane_scroll(0.25);
    wolf_ffi_app_state_push_layout(VERTICAL, 2, 1.0);
    wolf_ffi_app_state_commit_root();

    // Tab 1, D3: a lone terminal pane, focused on the drawer and zoomed on its pane.
    wolf_ffi_app_state_add_tab(
        TAB_IDS[1].to_owned(),
        D3.to_owned(),
        false,
        REF_DRAWER,
        0,
        REF_PANE,
        0,
    );
    wolf_ffi_app_state_push_pane(TERMINAL, D3.to_owned(), 1.0);
    wolf_ffi_app_state_commit_root();

    // Tab 2, D3 again: a lone edit pane, which the recency below makes D3's project state.
    wolf_ffi_app_state_add_tab(
        TAB_IDS[2].to_owned(),
        D3.to_owned(),
        true,
        REF_NONE,
        0,
        REF_NONE,
        0,
    );
    wolf_ffi_app_state_push_pane(EDIT, D3_RECENT_FILE.to_owned(), 1.0);
    wolf_ffi_app_state_commit_root();

    for tab in [0, 2, 1] {
        wolf_ffi_app_state_push_recency(tab);
    }

    // Window 1: no position, one empty tab with no root.
    wolf_ffi_app_state_add_window(W1_ID.to_owned(), false, W1.0, W1.1, W1.2, W1.3, 0);
    wolf_ffi_app_state_add_tab(
        TAB_IDS[3].to_owned(),
        String::new(),
        true,
        REF_NONE,
        0,
        REF_NONE,
        0,
    );

    wolf_ffi_app_state_commit();
    assert!(
        wolf_ffi_app_state_flush(),
        "wolf_ffi_app_state_flush must return true once the committed state's write is attempted"
    );

    let windows = wolf_ffi_app_state_window_state().windows();
    assert_eq!(
        windows.len(),
        2,
        "the committed state must read back as two windows; 0 means commit submitted nothing or \
         the read does not reach the shared store"
    );

    // --- IDs ---
    let read: Vec<(String, Vec<String>)> = windows
        .iter()
        .map(|w| (w.id(), w.tabs().iter().map(|t| t.id()).collect()))
        .collect();
    let added: Vec<(String, Vec<String>)> = vec![
        (
            W0_ID.to_owned(),
            TAB_IDS[..3].iter().map(|&id| id.to_owned()).collect(),
        ),
        (W1_ID.to_owned(), vec![TAB_IDS[3].to_owned()]),
    ];
    assert_eq!(
        read, added,
        "each window and tab must read back the ID it was added with, as (window, [tabs]). \
         Other IDs mean the builder or an accessor does not carry the ID, so a relaunch on \
         macOS would not keep it; \"\" means the accessor reads no ID"
    );

    // --- Window 0 ---
    let w0 = &windows[0];
    assert!(w0.has_position(), "window 0 was added with a position");
    assert_eq!(
        (w0.x(), w0.y(), w0.width(), w0.height()),
        W0,
        "window 0's frame (x, y, width, height)"
    );
    assert_eq!(w0.active_tab(), 0, "window 0's active tab");
    let tabs = w0.tabs();
    assert_eq!(tabs.len(), 3, "window 0 holds three tabs");

    let t0 = &tabs[0];
    assert_eq!(t0.directory(), D1, "tab 0's directory");
    assert_eq!(
        (t0.focused_kind(), t0.focused_index()),
        (REF_PANE, 1),
        "tab 0 is focused on pane 1"
    );
    assert_eq!(t0.zoomed_kind(), REF_NONE, "tab 0 is not zoomed");
    assert!(t0.sidebar_visible(), "tab 0's sidebar is visible");
    assert_eq!(
        t0.sidebar_mode(),
        MODE_SEARCH,
        "tab 0's sidebar shows search"
    );
    assert!(t0.has_query(), "tab 0's search query was set");
    assert_eq!(t0.query(), "TODO", "tab 0's search query");
    assert_eq!(
        (t0.case_sensitive(), t0.use_regex(), t0.all_files()),
        (ON, OFF, ON),
        "tab 0's toggles (case_sensitive, use_regex, all_files) as tristates"
    );
    assert!(t0.has_drawer(), "tab 0's drawer was set");
    assert!(t0.drawer_open(), "tab 0's drawer is open");
    assert_eq!(t0.drawer_share(), 0.375, "tab 0's drawer share");

    assert!(t0.has_root(), "tab 0 has a root");
    let root = t0.root();
    assert!(!root.is_pane(), "tab 0's root is a layout");
    assert_eq!(root.orientation(), VERTICAL, "tab 0's layout is vertical");
    assert_eq!(root.child_count(), 2, "tab 0's layout holds two panes");
    assert_eq!(
        (root.weight(0), root.weight(1)),
        (0.625, 0.375),
        "tab 0's layout weights, in child order"
    );
    let editor = root.child(0);
    assert!(editor.is_pane(), "tab 0's child 0 is a pane");
    assert_eq!(editor.kind(), EDIT, "tab 0's child 0 is an edit pane");
    assert_eq!(editor.path(), D1_FILE, "tab 0's edit pane path");
    assert!(editor.has_cursor(), "the edit pane's cursor was set");
    assert_eq!(
        (editor.cursor_line(), editor.cursor_col()),
        (12, 4),
        "the edit pane's cursor (line, col)"
    );
    assert!(editor.has_top_line(), "the edit pane's top line was set");
    assert_eq!(editor.top_line(), 7, "the edit pane's top line");
    assert!(!editor.has_scroll(), "an edit pane has no scroll");
    assert!(
        editor.in_place(),
        "tab 0's edit pane was marked with wolf_ffi_app_state_pane_in_place, so in_place() must \
         read true; false means the builder call or the reader drops the mode"
    );
    let viewer = root.child(1);
    assert_eq!(
        viewer.kind(),
        PREVIEW,
        "tab 0's child 1 was pushed as a preview pane; EDIT means push_pane drops the kind"
    );
    assert_eq!(viewer.path(), D1_FILE, "the preview pane's source path");
    assert!(viewer.has_scroll(), "the preview pane's scroll was set");
    assert_eq!(viewer.scroll(), 0.25, "the preview pane's scroll");
    assert!(
        !viewer.has_cursor() && !viewer.has_top_line(),
        "a preview pane has no cursor or top line"
    );

    let t1 = &tabs[1];
    assert_eq!(t1.directory(), D3, "tab 1's directory");
    assert_eq!(
        t1.focused_kind(),
        REF_DRAWER,
        "tab 1 is focused on the drawer"
    );
    assert_eq!(
        (t1.zoomed_kind(), t1.zoomed_index()),
        (REF_PANE, 0),
        "tab 1 is zoomed on pane 0"
    );
    assert!(!t1.sidebar_visible(), "tab 1's sidebar is hidden");
    assert_eq!(
        t1.sidebar_mode(),
        MODE_UNSET,
        "tab 1 never set a sidebar mode"
    );
    assert!(!t1.has_query(), "tab 1 never set a query");
    assert_eq!(
        (t1.case_sensitive(), t1.use_regex(), t1.all_files()),
        (UNSET, UNSET, UNSET),
        "tab 1 never set its toggles, so each reads UNSET"
    );
    assert!(!t1.has_drawer(), "tab 1 never set a drawer");
    let shell = t1.root();
    assert!(
        shell.is_pane() && shell.kind() == TERMINAL,
        "tab 1's root is a lone terminal pane"
    );
    assert_eq!(shell.path(), D3, "the terminal pane's directory");

    let t2 = &tabs[2];
    assert_eq!(t2.focused_kind(), REF_NONE, "tab 2 has no focus saved");
    let lone = t2.root();
    assert!(
        lone.is_pane() && lone.kind() == EDIT,
        "tab 2's root is a lone edit pane"
    );
    assert_eq!(lone.path(), D3_RECENT_FILE, "tab 2's edit pane path");
    assert!(
        !lone.has_cursor() && !lone.has_top_line(),
        "tab 2's edit pane never set a cursor or top line"
    );
    assert!(
        !lone.in_place(),
        "tab 2's edit pane was never marked in place, so in_place() must read false; true means \
         the reader answers true for any edit pane"
    );

    // --- Window 1 ---
    let w1 = &windows[1];
    assert!(
        !w1.has_position(),
        "window 1 was added without a position, so it must read back without one; true means \
         add_window stores x and y regardless"
    );
    assert_eq!(
        (w1.x(), w1.y(), w1.width(), w1.height()),
        (0.0, 0.0, W1.2, W1.3),
        "window 1 reads x and y as 0 without a position, and keeps its size"
    );
    let w1_tabs = w1.tabs();
    assert_eq!(w1_tabs.len(), 1, "window 1 holds one tab");
    let empty = &w1_tabs[0];
    assert_eq!(empty.directory(), "", "window 1's tab is an empty tab");
    assert!(!empty.has_root(), "an empty tab has no root");
    let placeholder = empty.root();
    assert!(
        placeholder.is_pane() && placeholder.kind() == EDIT && placeholder.path().is_empty(),
        "a tab with no root reads its root as an empty edit pane"
    );

    // --- Project states ---
    let project = wolf_ffi_app_state_project_state(D3.to_owned());
    assert!(
        project.found(),
        "D3 has open tabs, so it must have a project state"
    );
    assert!(
        project.has_position(),
        "D3's project state carries window 0's position"
    );
    assert_eq!(
        (project.x(), project.y(), project.width(), project.height()),
        W0,
        "D3's project state carries the frame of window 0, the window its tab came from"
    );
    let chosen = project.tab();
    assert_eq!(
        chosen.directory(),
        D3,
        "a project state's tab reads the directory asked for"
    );
    let chosen_root = chosen.root();
    assert_eq!(
        (chosen_root.kind(), chosen_root.path()),
        (EDIT, D3_RECENT_FILE.to_owned()),
        "no active tab is in D3, so window 0's most recently selected D3 tab, tab 2, must be \
         stored. The terminal of tab 1 means commit submitted no recency and the rule fell back \
         to tab order"
    );

    assert!(
        !wolf_ffi_app_state_project_state("/nowhere".to_owned()).found(),
        "a directory never opened has no project state"
    );

    // --- A minimized window, and a tab restored over a missing file ---
    let files = tempfile::tempdir().expect("failed to create the files tempdir");
    let directory = files.path().to_string_lossy().into_owned();
    let kept = files.path().join("kept.md");
    std::fs::write(&kept, "# kept\n").expect("failed to write the kept file");
    let kept = kept.to_string_lossy().into_owned();
    // Never created, so the restore must find it missing.
    let gone = files.path().join("gone.md").to_string_lossy().into_owned();

    wolf_ffi_app_state_begin();
    wolf_ffi_app_state_add_window(String::new(), true, W0.0, W0.1, W0.2, W0.3, 0);
    wolf_ffi_app_state_add_tab(
        String::new(),
        directory.clone(),
        true,
        REF_NONE,
        0,
        REF_PANE,
        1,
    );
    wolf_ffi_app_state_push_pane(EDIT, kept.clone(), 0.5);
    wolf_ffi_app_state_push_pane(EDIT, gone.clone(), 0.5);
    wolf_ffi_app_state_push_layout(VERTICAL, 2, 1.0);
    wolf_ffi_app_state_commit_root();
    wolf_ffi_app_state_push_recency(0);
    wolf_ffi_app_state_add_window(String::new(), true, W1.0, W1.1, W1.2, W1.3, 0);
    wolf_ffi_app_state_window_minimized(true);
    wolf_ffi_app_state_add_tab(
        String::new(),
        String::new(),
        false,
        REF_NONE,
        0,
        REF_NONE,
        0,
    );
    wolf_ffi_app_state_commit();
    assert!(
        wolf_ffi_app_state_flush(),
        "the second commit's write must be attempted within the flush timeout"
    );

    let windows = wolf_ffi_app_state_window_state().windows();
    assert_eq!(
        windows.len(),
        2,
        "the second commit must replace the first with its two windows"
    );
    assert!(
        !windows[0].minimized(),
        "window 0 was never marked minimized; true means the setter marks every window, not the \
         last one"
    );
    assert!(
        windows[1].minimized(),
        "window 1 was marked minimized right after it was added; false means the setter, the \
         stored row or the accessor drops the flag"
    );

    let tabs = windows[0].tabs();
    let saved = &tabs[0];
    assert_eq!(
        (saved.zoomed_kind(), saved.zoomed_index()),
        (REF_PANE, 1),
        "the saved tab keeps its zoom on pane 1: the store checks no file"
    );
    assert_eq!(
        saved.root().child(1).path(),
        gone,
        "the saved tab keeps the missing file's path: only the restore replaces it"
    );

    let restored = saved.restored();
    assert_eq!(
        restored.directory(),
        directory,
        "restored() keeps the tab's directory"
    );
    let root = restored.root();
    assert_eq!(
        root.child_count(),
        2,
        "restored() keeps the layout's two panes in place"
    );
    assert_eq!(
        root.child(0).path(),
        kept,
        "the pane on an existing file is kept as it was saved"
    );
    let replaced = root.child(1);
    assert_eq!(
        (replaced.is_pane(), replaced.kind(), replaced.path()),
        (true, EDIT, String::new()),
        "the edit pane on the missing file must restore as an empty edit pane in the same \
         position; the missing path means restored() applied no rule, so the rebuild would \
         :edit a file that is gone"
    );
    assert_eq!(
        restored.zoomed_kind(),
        REF_NONE,
        "the zoom named the pane restored empty, so restored() must drop it; PANE means the \
         zoom survives on an empty pane, which §5 forbids"
    );
}

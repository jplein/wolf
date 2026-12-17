//! Headless test of a saved tab no core holds going back to the store whole, as macOS resubmits
//! a launch's orphan (`specs/application-state.md` §5): the `FfiAppTab` launch read, pushed by
//! `wolf_ffi_app_state_add_loaded_tab`, writes back every field it was read with, its terminals'
//! numbers and names and its session's count of started terminals included, which the bridge's
//! accessors do not show.
//!
//! It seeds the state through a `wolf_core::AppStateStore` of its own, reads the tab back through
//! the bridge's process-wide store as launch does, resubmits it in a new window, and reads the
//! result through a fresh `AppStateStore`, which sees every field.
//!
//! The new window's ID is what tells a write from the seed standing: a window with no tab is left
//! out of the join (§4), and a join with no window left writes nothing (`AppStateStore::submit`),
//! so a tab the builder dropped leaves the seed's window in place.
//!
//! One `#[test]`: it sets the process-global `WOLF_STATE_DIR` before the bridge's store opens, and
//! that store is a process-wide `OnceLock`.

use std::time::Duration;

use wolf_core::app_state::{
    Frame, Node, Pane, Tab, TabContent, TabEntry, TabTerminals, TerminalLabel, WindowEntry,
};
use wolf_core::{AppStateStore, TabId, WindowId};
use wolf_ffi::{
    wolf_ffi_app_state_add_loaded_tab, wolf_ffi_app_state_add_window, wolf_ffi_app_state_begin,
    wolf_ffi_app_state_commit, wolf_ffi_app_state_flush, wolf_ffi_app_state_push_recency,
    wolf_ffi_app_state_window_state,
};

/// How long the seeding store's writer may take.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// The saved terminal pane's number and name, each distinct from the drawer's.
const PANE_NUMBER: u64 = 2;
const PANE_NAME: &str = "build";

/// The session's count of started terminals, and the open drawer's terminal's name.
const STARTED: u64 = 3;
const DRAWER_NAME: &str = "logs";

/// OT1: an orphan resubmitted through `wolf_ffi_app_state_add_loaded_tab` reads back with its
/// terminal pane's number and name and its tab's terminals.
#[test]
fn an_orphan_resubmitted_whole_keeps_its_terminals() {
    let state_dir = tempfile::tempdir().expect("failed to create the state tempdir");
    std::env::set_var("WOLF_STATE_DIR", state_dir.path());
    let project = state_dir.path().join("orphan");
    std::fs::create_dir(&project).expect("failed to create the orphan's directory");
    let directory = project.to_string_lossy().into_owned();

    let seed_window = WindowId::random();
    let seed_tab = TabId::random();
    let root = Node::Pane(Pane::Terminal {
        path: directory.clone(),
        number: Some(PANE_NUMBER),
        name: Some(PANE_NAME.to_owned()),
    });
    let terminals = TabTerminals {
        started: STARTED,
        drawer: Some(TerminalLabel {
            number: STARTED,
            name: Some(DRAWER_NAME.to_owned()),
        }),
    };
    {
        let seed = AppStateStore::open(state_dir.path());
        seed.submit(
            vec![WindowEntry {
                id: seed_window,
                frame: Frame {
                    x: Some(10.0),
                    y: Some(20.0),
                    width: 800.0,
                    height: 600.0,
                },
                active_tab: 0,
                minimized: false,
                tabs: vec![TabEntry::Saved(Tab {
                    id: seed_tab,
                    directory: directory.clone(),
                    content: TabContent {
                        root: Some(root.clone()),
                        terminals: Some(terminals.clone()),
                        ..TabContent::default()
                    },
                })],
            }],
            vec![vec![0]],
        );
        assert!(
            seed.flush(FLUSH_TIMEOUT),
            "premise: the seeding store's write must be attempted within {FLUSH_TIMEOUT:?}"
        );
    }

    let windows = wolf_ffi_app_state_window_state().windows();
    let read: Vec<(String, Vec<String>)> = windows
        .iter()
        .map(|w| (w.id(), w.tabs().iter().map(|t| t.id()).collect()))
        .collect();
    assert_eq!(
        read,
        vec![(seed_window.to_string(), vec![seed_tab.to_string()])],
        "premise: the bridge must read the seeded window and its tab, as (window, [tabs]), the \
         left value read and the right seeded"
    );
    let tab = windows[0].tabs().remove(0);

    let orphan_window = WindowId::random();
    wolf_ffi_app_state_begin();
    wolf_ffi_app_state_add_window(orphan_window.to_string(), true, 0.0, 0.0, 800.0, 600.0, 0);
    wolf_ffi_app_state_add_loaded_tab(&tab);
    wolf_ffi_app_state_push_recency(0);
    wolf_ffi_app_state_commit();
    assert!(
        wolf_ffi_app_state_flush(),
        "premise: the resubmit's write must be attempted within the bridge's flush timeout"
    );

    let state = AppStateStore::open(state_dir.path())
        .window_state()
        .expect("premise: the store must read back a window state");
    let written: Vec<(WindowId, Vec<TabId>)> = state
        .windows
        .iter()
        .map(|w| (w.id, w.tabs.iter().map(|t| t.id).collect()))
        .collect();
    assert_eq!(
        written,
        vec![(orphan_window, vec![seed_tab])],
        "OT1a: the state read back is the left value, as (window, [tabs]), and must be the \
         resubmitted window {orphan_window} holding the seeded tab {seed_tab}. The seed's window \
         {seed_window} means the resubmit wrote nothing, as when its window held no tab; another \
         tab ID means the tab was not pushed as read"
    );
    let written = &state.windows[0].tabs[0];
    assert_eq!(
        written.content.root,
        Some(root),
        "OT1b: the written tab's root is the left value and must be the seeded terminal pane, \
         number {PANE_NUMBER} and name {PANE_NAME:?}; a pane with number and name None means \
         they were dropped on the way back, and no root means the tree was"
    );
    assert_eq!(
        written.content.terminals,
        Some(terminals),
        "OT1c: the written tab's terminals are the left value and must be the seeded count of \
         {STARTED} started and the drawer's terminal {DRAWER_NAME:?}; None means they were \
         dropped on the way back, so a restored session would number its terminals from 1"
    );
}

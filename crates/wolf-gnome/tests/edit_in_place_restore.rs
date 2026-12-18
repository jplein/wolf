//! Test of the hand-off of a saved tab to a tab's core at the launch restore,
//! `wolf_gnome::pane_view::restore_saved_tab`, over a tab's core served inside the app, against a
//! real Neovim: the tab goes to core as saved, so an edit pane whose file is missing restores in
//! the mode it was saved in, whatever the setting (`specs/pane-model.md#restoring-a-saved-tab`).
//!
//! The case reads the setting from the binary's hermetic `wolf.sqlite`, which the server's core
//! reads too, so it holds [`SETTING_LOCK`] for its whole run and writes the setting before its
//! core starts. No display and no compositor: the function takes the tab's core cell, not a
//! widget. Requires `WOLF_NVIM_BIN`, which `common::config_in` panics without.

mod common;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use wolf_core::app_state::{Layout, Node, Pane, PaneOrientation, TabContent};
use wolf_core::{ClientOptions, EditMode, PaneLayout, RestorePhase, SessionClient, SettingsStore};
use wolf_gnome::pane_view::restore_saved_tab;
use wolf_gnome::tab_core::TabCore;
use wolf_gnome::tab_view::CoreCell;

use common::{
    config_in, hermetic_state_dir, unique_temp_dir, wake_channel, FlushWaiter, DEFAULT_COLS,
    DEFAULT_ROWS, FLUSH_TIMEOUT,
};

/// Held by every case for its whole run, since every core of the binary reads the setting from
/// one `wolf.sqlite`.
static SETTING_LOCK: Mutex<()> = Mutex::new(());

/// How often a case reads the layout again.
const POLL: Duration = Duration::from_millis(50);

/// Takes [`SETTING_LOCK`], whether or not a case that held it panicked.
fn hold_setting() -> MutexGuard<'static, ()> {
    SETTING_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A store on the binary's hermetic `wolf.sqlite`.
fn settings() -> SettingsStore {
    SettingsStore::open(&hermetic_state_dir())
}

/// A tab's core cell over a session server inside the test, started in `cwd`, and its waiter.
fn start_tab(cwd: PathBuf) -> (CoreCell, FlushWaiter) {
    let (wake, waiter) = wake_channel();
    let client = SessionClient::start_in_process(
        config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS),
        wake,
        ClientOptions::default(),
    )
    .expect("SessionClient::start_in_process failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    let cell: CoreCell = Rc::new(RefCell::new(Some(TabCore {
        client: Box::new(client),
        session: None,
        machine: None,
    })));
    (cell, waiter)
}

/// Runs `read` over the cell's core until `done` holds of its answer or [`FLUSH_TIMEOUT`]
/// passes, and returns the last answer.
fn poll_core<T>(
    cell: &CoreCell,
    waiter: &FlushWaiter,
    read: impl Fn(&TabCore) -> T,
    done: impl Fn(&T) -> bool,
) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = {
            let core = cell.borrow();
            read(core.as_ref().expect("the case's core was taken out"))
        };
        if done(&seen) || Instant::now() >= deadline {
            return seen;
        }
        waiter.drain();
        std::thread::sleep(POLL);
    }
}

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
    })
}

/// Closes the case's core.
fn close(cell: &CoreCell) {
    let Some(core) = cell.borrow_mut().take() else {
        panic!("the case's core was taken out");
    };
    core.close(false);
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
    close(&cell);
}

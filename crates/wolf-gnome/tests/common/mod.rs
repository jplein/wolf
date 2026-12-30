//! Shared helpers for `wolf-gnome` integration tests. Those the wolf-core and wolf-ffi tests share
//! too are re-exported from the `wolf_test_support` crate.
//!
//! The real-nvim tests drive a real, hermetic Neovim process (no mocks). [`require_nvim_bin`]
//! panics rather than skips when no pinned Neovim resolves, so a misconfigured environment
//! surfaces at once. [`config_in`] is the state-dir funnel: every core built from its config
//! runs against a throwaway `WOLF_STATE_DIR`, never the user's own Wolf state dir.
//!
//! The helpers defined below are wolf-gnome's own, for the edit-in-place tests: [`start_tab`],
//! [`poll_core`] and [`close_tab`] over a tab's core served inside the test.

#![allow(dead_code, unused_imports)] // Not every helper is used by every test binary.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use wolf_core::{ClientOptions, SessionClient};
use wolf_gnome::tab_core::TabCore;
use wolf_gnome::tab_view::CoreCell;

pub use wolf_test_support::{
    assert_child_passed, config, config_in, frame_of, frame_text, hermetic_state_dir,
    init_lua_path, list_tree, open_session, plant_home, planted_home_or_return, poll_frame,
    require_nvim_bin, run_child, sh_script, start_core_sized, start_served_sized, unique_temp_dir,
    wait_for_text, wake_channel, write_executable, FlushWaiter, ScratchDir, DEFAULT_COLS,
    DEFAULT_ROWS, FLUSH_TIMEOUT, PLANT_BODY, PLANT_ENV, PLATFORM_STATE_REL,
};

/// How often [`poll_core`] reads the core again.
const POLL: Duration = Duration::from_millis(50);

/// A tab's core cell over a session server inside the test, started in `cwd`, and its waiter.
pub fn start_tab(cwd: PathBuf) -> (CoreCell, FlushWaiter) {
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
pub fn poll_core<T>(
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

/// Closes the case's core.
pub fn close_tab(cell: &CoreCell) {
    let Some(core) = cell.borrow_mut().take() else {
        panic!("the case's core was taken out");
    };
    core.close(false);
}

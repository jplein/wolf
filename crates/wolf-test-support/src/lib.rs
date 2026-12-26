//! The real-`WolfCore` test harness shared by the wolf-core, wolf-ffi and wolf-gnome
//! integration tests.
//!
//! The tests drive a real, hermetic Neovim process (no mocks). This crate resolves the pinned
//! nvim, the captive `init.lua` and Bazel runfiles, gives each core a temp cwd and the process a
//! throwaway `WOLF_STATE_DIR`, builds `CoreConfig`s, waits on the wake channel, and opens and
//! reads terminal sessions. It also holds the re-exec harness of the state-isolation guards,
//! which re-run a test binary under a scratch `HOME`, and the Lighthouse colour oracle, which
//! reads a test's expected colours from the pinned `lighthouse.lua`. Every script or binary a
//! test runs is written through [`write_executable`], and a built binary that a test runs from a
//! path of its own is linked through [`link_executable`], which shares one copy across processes,
//! or, on macOS, where the test's subject is the binary's metadata, cloned through
//! `clone_executable`.
//!
//! Each consumer re-exports what its tests use through its own `tests/common/mod.rs`, and keeps
//! its crate-specific helpers there. It is a dev-dependency only, never a normal dependency of a
//! shipped crate.

mod core_config;
mod executable;
mod lighthouse;
mod reexec;
mod resolve;
mod ssh;
mod terminal;
mod wake;

use std::time::Duration;

pub use core_config::{config, config_in, fresh_cwd, hermetic_state_dir, unique_temp_dir};
#[cfg(target_os = "macos")]
pub use executable::clone_executable;
pub use executable::{link_executable, write_executable};
pub use lighthouse::{rgb8, Background, Lighthouse, LIGHTHOUSE_DIR_ENV};
pub use reexec::{
    assert_child_passed, list_tree, plant_home, planted_home_or_return, run_child, ScratchDir,
    PLANT_BODY, PLANT_ENV, PLATFORM_STATE_REL,
};
pub use resolve::{
    init_lua_path, nvim_bin_or_skip, require_nvim_bin, resolve_runfile_value, resolve_test_runfile,
    rg_bin_or_skip, NVIM_SKIP_ENV,
};
pub use ssh::ssh_stand_in;
pub use terminal::{
    frame_of, frame_text, open_session, pin_default_shell, poll_frame, sh_script, wait_for_text,
};
pub use wake::{
    recording_wake_channel, start_core_sized, start_served_sized, wake_channel, FlushWaiter,
    WakeLog,
};

/// Default grid width used by most tests, in columns.
pub const DEFAULT_COLS: u16 = 80;
/// Default grid height used by most tests, in rows.
pub const DEFAULT_ROWS: u16 = 24;

/// Generous timeout to absorb nvim `--embed` startup + first redraw flush.
/// nvim startup is not instantaneous and redraw is never synchronous, so we wait
/// well beyond the expected latency before declaring failure.
/// The bound is not sized for a kernel I/O stall: a test that runs while a relinking
/// build is still being written back can stall past it, so on Linux the gate flushes
/// that writeback first. See notes/gates.sh.md#linux-gates
pub const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Gap between two tries of a polling helper, such as [`poll_frame`].
pub const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Strips backslash escapes from a completion word, so a space-containing filename compares the
/// same whether Neovim reports it raw (`File A.md`) or shell-escaped (`File\ A.md`). Which form a
/// popupmenu item carries depends on the environment, so assertions normalize first.
#[must_use]
pub fn deescape(s: &str) -> String {
    s.chars().filter(|&c| c != '\\').collect()
}

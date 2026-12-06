//! Integration test of the modes Wolf gives its state directories, from
//! `notes/crates-wolf-core-src-decisions.md#private-state`: every directory a core start
//! creates under the state directory is `0700`, and Wolf's own existing ones, the state
//! directory itself, the swap root, the spell and the backup directory, are tightened to `0700`
//! when they grant their group or others anything. A real, hermetic Neovim is started, so the
//! directories are the ones a real start makes.
//!
//! The binary is its own because it widens the hermetic state directory before its only core
//! starts, which a neighbouring test's core would otherwise race.
//!
//! ## Premises about the components
//!
//! - The test process's umask leaves a new directory's group or other bits set, as `022` does
//!   under cargo and Bazel. Otherwise a directory created with the default mode would pass the
//!   "created private" assertions by itself. [`assert_umask_leaves_group_or_other_bits`]
//!   measures it before the core starts.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use common::{fresh_cwd, hermetic_state_dir, start_core_at};

/// The mode every state directory must have: the user's alone.
const PRIVATE_DIR: u32 = 0o700;

/// The mode the test widens Wolf's existing directories to before the core starts.
const WIDE_DIR: u32 = 0o755;

/// The permission bits of `path`.
fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path)
        .unwrap_or_else(|e| panic!("failed to read the metadata of {}: {e}", path.display()))
        .permissions()
        .mode()
        & 0o777
}

/// Sets `path`'s permission bits to `mode`.
fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .unwrap_or_else(|e| panic!("failed to set {} to {mode:o}: {e}", path.display()));
}

/// Fails unless a directory created with the default mode in `parent` has a group or other bit.
fn assert_umask_leaves_group_or_other_bits(parent: &Path) {
    let probe = parent.join("umask-probe");
    std::fs::create_dir(&probe)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", probe.display()));
    let mode = mode_of(&probe);
    assert_ne!(
        mode & 0o077,
        0,
        "premise: a directory created with the default mode must grant its group or others \
         something, as under a 022 umask; {} is {mode:o}. With this umask a directory created \
         without an explicit mode is already private, so the created-private assertions below \
         could not fail.",
        probe.display()
    );
}

/// Fails unless `path` is [`PRIVATE_DIR`], naming what it is and why it must be.
fn assert_private(path: &Path, what: &str) {
    let mode = mode_of(path);
    assert_eq!(
        mode,
        PRIVATE_DIR,
        "{what} ({}) must be {PRIVATE_DIR:o} after a core start, not {mode:o}. {WIDE_DIR:o} on a \
         directory the test widened means the start did not tighten it; a group or other bit on \
         one the start created means it was created with the umask's mode.",
        path.display()
    );
}

#[test]
fn core_start_keeps_the_state_directories_private() {
    let state = hermetic_state_dir();
    set_mode(&state, WIDE_DIR);
    for sub in ["swap", "spell", "backup"] {
        let dir = state.join(sub);
        std::fs::create_dir(&dir)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
        set_mode(&dir, WIDE_DIR);
    }

    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    assert_umask_leaves_group_or_other_bits(&cwd);
    let project_swap = wolf_core::state::swap_dir_for(&cwd)
        .expect("swap_dir_for must resolve under the state dir");
    assert!(
        !project_swap.exists(),
        "premise: the project's swap directory {} must not exist before the core starts, so the \
         start creates it.",
        project_swap.display()
    );
    for created in ["runtime_user", "parsers_user"] {
        assert!(
            !state.join(created).exists(),
            "premise: {created} must not exist before the core starts, so the start creates it."
        );
    }

    let (core, _waiter) = start_core_at(cwd);

    assert_private(&state, "the state directory, widened before the start");
    assert_private(
        &state.join("swap"),
        "the swap root, widened before the start",
    );
    assert_private(
        &project_swap,
        "the project's swap directory, created by the start",
    );
    assert_private(
        &state.join("spell"),
        "the spell directory, widened before the start",
    );
    assert_private(
        &state.join("backup"),
        "the backup directory, widened before the start",
    );
    assert_private(
        &state.join("parsers_user"),
        "parsers_user, created by the start",
    );
    assert_private(
        &state.join("runtime_user"),
        "runtime_user, created by the start",
    );

    core.shutdown().expect("shutdown should be Ok");
}

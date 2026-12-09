//! Integration test for the `wolf-ffi` RECENT-DIRECTORIES bridge accessor:
//!
//!   * `WolfCoreHandle::recent_dirs(&self) -> Vec<String>` — returns the GLOBAL
//!     recent-directories MRU newest-first (capped at 20), as owned Strings;
//!     an empty `Vec` when the store is disabled/unreadable or the core is gone.
//!     It delegates to `WolfCore::recent_dirs()` and maps each `PathBuf` via
//!     `to_string_lossy().into_owned()`.
//!
//! The store records every cwd change but nvim's initial launch cwd (`wolf_core::redraw::fold`
//! skips the flagged initial emit), writes to `<state_dir>/wolf.sqlite`, and
//! is GLOBAL, so the test asserts membership and order rather than length.
//!
//! `recent_dirs()` omits an entry that is not an existing directory when it is read,
//! and never prunes the store. After recording A then B, the test deletes A and
//! asserts it is omitted while B stays, then recreates A and asserts it is listed
//! again after B: nothing records A in between, so its return proves the row was kept.
//!
//! Last, `WolfCoreHandle::record_recent_dir(path)`, the record Open Folder makes for a tab whose
//! Neovim starts in the folder, puts the launch cwd, which no `chdir` recorded, at rank 0.
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It stages `WOLF_STATE_DIR` to a tempdir BEFORE start,
//! reuses `tests/common/mod.rs`, and polls `read_frame()` until attached.
//!
//! The `//crates/wolf-ffi:recent_dirs` `rust_test` target runs this file under
//! Bazel.
//!
//! ## SINGLE #[test]
//!
//! The whole flow lives in ONE `#[test]` because it mutates the process-global
//! `WOLF_STATE_DIR` env var (the `state_dir()` determinism hook, where the store
//! opens `wolf.sqlite` once at core start): with a single test in this
//! binary there is nothing to race, so no env lock is needed.

mod common;

use std::path::PathBuf;

use common::{canonicalize, poll_last, start_attached, wait_for_cwd};

#[test]
fn recent_dirs_reports_chdir_targets_newest_first() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // Private state dir before start: `wolf.sqlite` opens under it once, in `WolfCore::start`.
    // Safe to mutate because this binary has one test; keep the guard alive past `shutdown()`.
    let state_dir = tempfile::tempdir().expect("failed to create temp state dir");
    std::env::set_var("WOLF_STATE_DIR", state_dir.path());

    // A fresh temp cwd for nvim's launch (its own MRU/state must outlive the
    // session), kept alive until after `shutdown()`.
    let tmp_cwd = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Attach ---------------------------------------------------------
    let handle = start_attached(tmp_cwd.path());

    // --- 2. chdir into A, then B; wait for cwd() to follow each. Canonicalized against the
    // macOS `/var` -> `/private/var` symlink.
    let dir_a = tempfile::tempdir().expect("failed to create temp chdir target A");
    let dir_b = tempfile::tempdir().expect("failed to create temp chdir target B");
    let canonical_a = dir_a
        .path()
        .canonicalize()
        .expect("failed to canonicalize chdir target A");
    let canonical_b = dir_b
        .path()
        .canonicalize()
        .expect("failed to canonicalize chdir target B");

    handle.chdir(dir_a.path().to_string_lossy().into_owned());
    wait_for_cwd(&handle, &canonical_a);

    handle.chdir(dir_b.path().to_string_lossy().into_owned());
    wait_for_cwd(&handle, &canonical_b);

    // --- 3. The MRU write can land after cwd() flips, so poll until both appear. The list is
    // global, so assert membership and order, not length.
    let recent: Vec<PathBuf> = poll_last(
        || {
            handle
                .recent_dirs()
                .iter()
                .map(|p| canonicalize(p))
                .collect()
        },
        |recent: &Vec<PathBuf>| recent.contains(&canonical_a) && recent.contains(&canonical_b),
    );
    let idx_a = recent.iter().position(|p| *p == canonical_a);
    let idx_b = recent.iter().position(|p| *p == canonical_b);

    // --- 4. Assert: non-empty, newest-first, B before A, A present ---------
    assert!(
        !recent.is_empty(),
        "recent_dirs() should be non-empty after two chdirs, got {recent:?}"
    );
    let idx_a = idx_a.unwrap_or_else(|| {
        panic!("recent_dirs() should contain chdir target A ({canonical_a:?}), got {recent:?}")
    });
    let idx_b = idx_b.unwrap_or_else(|| {
        panic!("recent_dirs() should contain chdir target B ({canonical_b:?}), got {recent:?}")
    });
    assert_eq!(
        recent[0], canonical_b,
        "recent_dirs()[0] should be the newest chdir target B (newest-first), got {recent:?}"
    );
    assert!(
        idx_b < idx_a,
        "B ({canonical_b:?}, idx {idx_b}) should precede A ({canonical_a:?}, idx {idx_a}) \
         newest-first, got {recent:?}"
    );

    // --- 5. Delete A (nvim sits in B): it is omitted on read, B stays -----
    std::fs::remove_dir(&canonical_a).expect("failed to delete chdir target A");
    let after_delete: Vec<PathBuf> = handle
        .recent_dirs()
        .iter()
        .map(|p| canonicalize(p))
        .collect();
    assert!(
        after_delete.contains(&canonical_b),
        "B ({canonical_b:?}) still exists and must stay listed after A is deleted; its \
         absence means the filter drops existing folders too. Got {after_delete:?}"
    );
    assert!(
        !after_delete.contains(&canonical_a),
        "A ({canonical_a:?}) no longer exists and must be omitted; its presence means \
         recent_dirs() does not filter vanished folders on read. Got {after_delete:?}"
    );

    // --- 6. Recreate A: nothing records it again, so its return proves the store kept it.
    std::fs::create_dir(&canonical_a).expect("failed to recreate chdir target A");
    let after_recreate: Vec<PathBuf> = handle
        .recent_dirs()
        .iter()
        .map(|p| canonicalize(p))
        .collect();
    let idx_b = after_recreate.iter().position(|p| *p == canonical_b);
    let idx_a = after_recreate.iter().position(|p| *p == canonical_a);
    let (Some(idx_a), Some(idx_b)) = (idx_a, idx_b) else {
        panic!(
            "after recreating A, both A ({canonical_a:?}) and B ({canonical_b:?}) must be \
             listed; a missing A means the deleted row was pruned from the store rather \
             than filtered on read. Got {after_recreate:?}"
        );
    };
    assert!(
        idx_b < idx_a,
        "the recreated A ({canonical_a:?}, idx {idx_a}) must keep its place after B \
         ({canonical_b:?}, idx {idx_b}); A first means it was re-recorded. Got {after_recreate:?}"
    );

    // --- 7. record_recent_dir: Open Folder's record of the launch dir, which core's fold skips.
    let canonical_launch = tmp_cwd
        .path()
        .canonicalize()
        .expect("failed to canonicalize the launch cwd");
    let before_record: Vec<PathBuf> = handle
        .recent_dirs()
        .iter()
        .map(|p| canonicalize(p))
        .collect();
    assert!(
        !before_record.contains(&canonical_launch),
        "precondition: the launch cwd ({canonical_launch:?}) must be unrecorded before \
         record_recent_dir, or its arrival on top proves nothing. Got {before_record:?}"
    );
    handle.record_recent_dir(tmp_cwd.path().to_string_lossy().into_owned());
    let after_record = handle.recent_dirs();
    assert_eq!(
        after_record.first().map(|p| canonicalize(p)),
        Some(canonical_launch.clone()),
        "record_recent_dir must put the launch cwd ({canonical_launch:?}) at rank 0; B on top \
         means the handle recorded nothing. Got {after_record:?}"
    );

    // --- 8. Shutdown: clean teardown ---------------------------------------
    handle.shutdown();

    std::env::remove_var("WOLF_STATE_DIR");
    drop(dir_a);
    drop(dir_b);
    drop(tmp_cwd);
    drop(state_dir);
}

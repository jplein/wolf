//! Integration test for the `wolf-ffi` per-pane statusbar bridge surface.
//!
//! This drives the RUST half of the statusbar machinery against a REAL, hermetic
//! Neovim — NO mocks, per the project testing policy. It is the sibling of
//! `panes.rs` (same staging, reusing
//! `tests/common/mod.rs`) but exercises the opaque `FfiPaneStatus` surface:
//!
//!   * `WolfCoreHandle::pane_status_for_grid(grid: u64) -> FfiPaneStatus`
//!   * `FfiPaneStatus::filename() -> String`
//!   * `FfiPaneStatus::display_path() -> String`
//!   * `FfiPaneStatus::abs_path() -> String`
//!
//! The `//crates/wolf-ffi:pane_status` `rust_test` target runs this file under Bazel.
//!
//! ## What this asserts
//!
//! A file opened under the session cwd surfaces its base name via
//! `pane_status_for_grid(grid).filename()` with a non-empty cwd-relative
//! `display_path()`, and its `abs_path()` equals the opened file's CANONICAL
//! absolute path (the raw, never-relativized buffer path core stores — canonical
//! because `apply_buffers` canonicalizes each `nvim_buf_get_name`); and after a
//! `:vsplit` + opening a SECOND file in the new window, the two window grids report
//! DISTINCT filenames (per-window, not global).
//!
//! A second test opens the terminal drawer with `toggle_terminal()` and asserts
//! that its grid, which shows a core session's unnamed placeholder, reports the
//! session's shell, `filename() == "sh"`, with an empty `display_path()` and
//! `abs_path()`. It pins `SHELL` to `/bin/sh` before start, because the drawer runs
//! the default shell. The first test opens no terminal, so the process-global
//! `SHELL` does not reach what it asserts.

mod common;

use common::{
    live_windows, poll_last, poll_until, send_ex_command, start_attached, wait_for_intent,
};

/// `intent_kind::DRAWER_OPEN`, the open path's intent naming the drawer window.
const INTENT_DRAWER_OPEN: u8 = 2;

#[test]
fn pane_status_reports_filename_and_path_per_grid() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd; two files created INSIDE it so their buffer paths are
    // deterministic and canonicalizable (cwd-relative display path).
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join("alpha.md"), "# alpha\n").expect("failed to write alpha.md");
    std::fs::write(tmp.path().join("beta.md"), "# beta\n").expect("failed to write beta.md");

    // --- 1. Attach ---------------------------------------------------------
    let handle = start_attached(tmp.path());

    // --- 2. Baseline: exactly one window grid >= 2 --------------------------
    let baseline = poll_last(|| live_windows(&handle), |baseline| !baseline.is_empty());
    assert_eq!(
        baseline.len(),
        1,
        "exactly one editor window grid at startup (got {baseline:?})"
    );
    let (original_grid, _original_win) = baseline[0];

    // --- 3. Open a file under cwd; poll pane_status_for_grid(original) -------
    send_ex_command(&handle, ":e alpha.md");

    poll_until(
        &format!(
            "pane_status_for_grid({original_grid}) to report alpha.md with a non-empty \
             display_path (filename, display_path)"
        ),
        || {
            let st = handle.pane_status_for_grid(original_grid);
            (st.filename(), st.display_path())
        },
        |(filename, display_path)| filename == "alpha.md" && !display_path.is_empty(),
    );

    // --- 3b. abs_path() is raw but canonicalized by core's `apply_buffers`, so compare against a
    // canonicalized expectation (macOS `/var` -> `/private/var`).
    let expected_abs = std::fs::canonicalize(tmp.path().join("alpha.md"))
        .expect("alpha.md should canonicalize to an absolute path")
        .to_string_lossy()
        .into_owned();
    let abs_path = handle.pane_status_for_grid(original_grid).abs_path();
    assert_eq!(
        abs_path, expected_abs,
        "pane_status_for_grid({original_grid}).abs_path() should equal alpha.md's \
         canonical absolute path"
    );

    // --- 4. vsplit; poll windows() until two grids --------------------------
    send_ex_command(&handle, ":vsplit");
    let after_split = poll_last(
        || live_windows(&handle),
        |after_split| after_split.len() >= 2,
    );
    assert_eq!(
        after_split.len(),
        2,
        "after :vsplit there should be exactly two window grids (got {after_split:?})"
    );

    // --- 5. Open a DIFFERENT file in the new window; poll distinct names -----
    send_ex_command(&handle, ":e beta.md");

    let names: Vec<String> = poll_until(
        "the two grids to report DISTINCT filenames",
        || {
            live_windows(&handle)
                .iter()
                .map(|(g, _)| handle.pane_status_for_grid(*g).filename())
                .collect()
        },
        |names: &Vec<String>| {
            names.len() >= 2
                && names.iter().any(|n| n == "alpha.md")
                && names.iter().any(|n| n == "beta.md")
        },
    );
    assert!(
        names.iter().any(|n| n == "alpha.md"),
        "one window grid should report alpha.md (got {names:?})"
    );
    assert!(
        names.iter().any(|n| n == "beta.md"),
        "the other window grid should report beta.md (got {names:?})"
    );

    // --- 6. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}

#[test]
fn pane_status_reports_shell_name_for_terminal_drawer() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // The drawer runs the default shell, so its name is fixed by pinning `SHELL`.
    common::pin_default_shell();

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Attach ---------------------------------------------------------
    let handle = start_attached(tmp.path());

    // --- 2. Open the drawer; poll for its window's grid and its session.
    let _ = handle.drain_intents();
    handle.toggle_terminal();
    let drawer_win = wait_for_intent(
        &handle,
        INTENT_DRAWER_OPEN,
        "the DRAWER_OPEN intent after toggle_terminal()",
    );
    let (drawer_grid, _session) = poll_until(
        &format!(
            "the drawer window {drawer_win} to have a grid and a session (grid, session); \
             without a session the status has nothing to name"
        ),
        || {
            (
                handle.grid_for_win(drawer_win),
                handle.win_buffer(drawer_win).terminal(),
            )
        },
        |&(grid, session)| grid != 0 && session != 0,
    );

    // --- 3. The drawer's statusbar strings ------------------------------------
    let st = handle.pane_status_for_grid(drawer_grid);
    assert_eq!(
        (st.filename(), st.display_path(), st.abs_path()),
        ("sh".to_owned(), String::new(), String::new()),
        "the drawer pane must display as its session's shell, `sh`, with empty paths. \
         `[No Name]` means pane_status read the unnamed placeholder instead of the session; a \
         `term://` path means the drawer is still a Neovim terminal buffer"
    );

    // --- 4. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}

//! Integration test for `WolfCoreHandle::win_buffer(win) -> FfiWinBuffer`, the
//! per-window read the macOS state commit resolves each pane leaf through.
//!
//! The read is keyed by the window handle it is given, so a pane that is not the active one
//! reports its own buffer rather than the active pane's. The test splits the startup window,
//! opens a second file in the new, active window, and reads the first window.
//!
//! It drives a REAL, hermetic Neovim, with no mocks, reusing `tests/common/mod.rs`.
//!
//! ## Premise measured, not assumed
//!
//! `split_vertical` leaves the new window current. The test polls `active_win()` for it before
//! opening the second file, so the window it then reads is not the active one, and a read of
//! the active window could not pass for a read of the window named.
//!
//! ## SINGLE #[test]
//!
//! The flow is one `#[test]`, shaped like `file_actions.rs`: it sets the process-global
//! `WOLF_STATE_DIR` to a temp dir for the shutdown flush, so a second test in this
//! binary would race it.

mod common;

use std::path::Path;

use common::{live_window_count, live_windows, poll, start_attached};
use wolf_ffi::WolfCoreHandle;

/// A window handle Neovim never allocates (they start at 1000 and count up).
const UNKNOWN_WIN: i64 = i64::MAX;

/// The canonical path string `win_buffer` reports for `path`.
fn canon(path: &Path) -> String {
    path.canonicalize()
        .expect("fixture should canonicalize")
        .to_string_lossy()
        .into_owned()
}

/// Whether `win_buffer(win)` reports `win` showing `expected`.
fn reports(handle: &WolfCoreHandle, win: i64, expected: &str) -> bool {
    let wb = handle.win_buffer(win);
    wb.reported() && wb.abs_path() == expected
}

#[test]
fn win_buffer_reads_the_window_it_names() {
    let Some(_nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };

    // Hermetic state dir for the shutdown flush (never the user's real state dir).
    let state_dir = tempfile::tempdir().expect("failed to create temp state dir");
    std::env::set_var("WOLF_STATE_DIR", state_dir.path());

    let cwd = tempfile::tempdir().expect("failed to create temp cwd directory");
    let file_a = cwd.path().join("alpha.md");
    let file_b = cwd.path().join("beta.md");
    std::fs::write(&file_a, "# Alpha\n").expect("failed to write alpha.md");
    std::fs::write(&file_b, "# Beta\n").expect("failed to write beta.md");
    let canon_a = canon(&file_a);
    let canon_b = canon(&file_b);

    let handle = start_attached(cwd.path());
    poll("a single live editor window at startup", || {
        live_window_count(&handle) == 1
    });
    let win1 = live_windows(&handle)[0].1;

    handle.open(file_a.to_string_lossy().into_owned());
    poll("win_buffer(win1) to report alpha.md", || {
        reports(&handle, win1, &canon_a)
    });

    // --- A second window becomes the active one and shows beta.md.
    handle.split_vertical();
    poll(
        "two live windows with the new one, not win1, active (the premise)",
        || {
            let wins = live_windows(&handle);
            let active = handle.active_win();
            wins.len() == 2 && active != win1 && wins.iter().any(|&(_, win)| win == active)
        },
    );
    let win2 = handle.active_win();
    handle.open(file_b.to_string_lossy().into_owned());
    poll("win_buffer(win2) to report beta.md", || {
        reports(&handle, win2, &canon_b)
    });

    let inactive = handle.win_buffer(win1);
    assert!(
        inactive.reported(),
        "win_buffer(win1) must report win1, a live window that is not the active one: false \
         means the read reports only some windows, so such a pane persists no file"
    );
    assert_eq!(
        inactive.abs_path(),
        canon_a,
        "win_buffer(win1) must report win1's own buffer, alpha.md, while win2 {win2} is active \
         showing beta.md. beta.md means it read the active window instead of win1; \"\" means it \
         lost the path; anything else is not the canonical path the persisted layout stores"
    );

    let unknown = handle.win_buffer(UNKNOWN_WIN);
    assert!(
        !unknown.reported(),
        "win_buffer must not report a window Neovim never had: true makes an unbound leaf \
         look reported, and its tab is persisted with an empty path"
    );
    assert_eq!(
        unknown.abs_path(),
        "",
        "an unreported window's abs_path must be empty"
    );

    handle.shutdown();
    let gone = handle.win_buffer(win1);
    assert!(
        !gone.reported(),
        "win_buffer must report nothing once the core is gone: true persists a dead core's \
         stale map"
    );
    assert_eq!(
        gone.abs_path(),
        "",
        "abs_path must be empty once the core is gone"
    );

    std::env::remove_var("WOLF_STATE_DIR");
    drop(cwd);
    drop(state_dir);
}

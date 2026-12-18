//! Integration test for the `wolf-ffi` COMMAND-PALETTE bridge session: the opaque
//! `FfiCommandPalette` returned by `WolfCoreHandle::command_palette()`, its
//! `add_window` / `record` mutators, and its `ranked(query, max) ->
//! Vec<FfiCommandRow>` ranker with the per-row accessors.
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is modeled on `tests/recent_dirs.rs` (staging
//! `WOLF_STATE_DIR` to a tempdir BEFORE start, `chdir` + poll to populate the
//! recent-dirs MRU), reusing `tests/common/mod.rs`.
//!
//! The `//crates/wolf-ffi:command_palette` `rust_test` target runs this file under
//! Bazel. Bridge surface (row kinds mirror `mod palette_row_kind` in `src/discriminants.rs`):
//!   * `WolfCoreHandle::command_palette(&self) -> FfiCommandPalette`
//!   * `FfiCommandPalette::add_window(&self, index: u16, cwd: String)`
//!   * `FfiCommandPalette::record(&self, key: String)`
//!   * `FfiCommandPalette::ranked(&self, query: String, max: usize) -> Vec<FfiCommandRow>`
//!   * `FfiCommandRow`: `display() -> String`, `row_kind() -> u8`,
//!     `command_kind() -> u8`, `window_index() -> u16`, `path() -> String`,
//!     `machine() -> String`, `mru_key() -> String`
//!
//! Another machine's folder is recorded straight into the folder MRU through
//! `wolf_core::RecentDirs::record_remote`, since a handle on another machine needs `ssh`.
//!
//! ## SINGLE #[test]
//!
//! The whole flow lives in ONE `#[test]` because it mutates the process-global
//! `WOLF_STATE_DIR` env var (the command and folder MRU stores in `wolf.sqlite`
//! open at `state_dir()` once at core start): with a single test in this binary
//! there is nothing to race, so no env lock is needed (the precedent is
//! `tests/recent_dirs.rs`).

mod common;

use std::path::Path;

use common::{canonicalize, poll, start_attached, wait_for_cwd};
use wolf_ffi::{wolf_ffi_command_kind, wolf_ffi_command_kind_end, wolf_ffi_command_kind_retired};

/// A `max` large enough that the assembled candidate set is never truncated (the
/// static rows plus a handful of windows/recent dirs stay well under this).
const RANKED_MAX: usize = 100;

/// The window index handed to `add_window` (a distinctive value so the returned
/// switch-window row's `window_index()` is unambiguous).
const WINDOW_INDEX: u16 = 7;

/// The cwd handed to `add_window`. It is a plain label carried into the row's
/// display + mru_key; the row's `path()` stays empty (only OPEN_RECENT rows carry
/// a path).
const WINDOW_CWD: &str = "/tmp/x";

// -- palette_row_kind discriminants (mirror `mod palette_row_kind`) -------------
/// `FfiCommandRow::row_kind()` for a static registry command.
const ROW_KIND_STATIC: u8 = 0;
/// `FfiCommandRow::row_kind()` for a "Switch to Window" row.
const ROW_KIND_SWITCH_WINDOW: u8 = 1;
/// `FfiCommandRow::row_kind()` for an "Open Recent Folder" row.
const ROW_KIND_OPEN_RECENT: u8 = 2;

/// The machine of the recorded folder of another machine, by the name given to `ssh`.
const REMOTE_MACHINE: &str = "devbox";
/// That folder's path on [`REMOTE_MACHINE`], which no check reads on this machine.
const REMOTE_PATH: &str = "/w/remote";

/// The registry `id` of the palette's own invoking command, which must not appear as a row.
const COMMAND_PALETTE_ID: &str = "command_palette";
/// The registry `id` (== static mru_key) of Minimize Window, recorded for the MRU round-trip.
const MINIMIZE_MRU_KEY: &str = "minimize_window";

/// Blocks until `handle.recent_dirs()` contains `target` (the fire-and-forget MRU write can
/// land a beat after `cwd()` flips).
fn wait_for_recent_dir(handle: &wolf_ffi::WolfCoreHandle, target: &Path) {
    poll(&format!("recent_dirs() to contain {target:?}"), || {
        handle
            .recent_dirs()
            .iter()
            .any(|p| canonicalize(p) == target)
    });
}

/// True if any row is a STATIC row for the given `command_kind`.
fn has_static_command(rows: &[wolf_ffi::FfiCommandRow], command_kind: u8) -> bool {
    rows.iter()
        .any(|r| r.row_kind() == ROW_KIND_STATIC && r.command_kind() == command_kind)
}

#[test]
fn command_palette_ranks_static_dynamic_and_mru_rows() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // Private state dir before start: the MRU stores open under it once, in `WolfCore::start`.
    // Safe to mutate because this binary has one test; keep the guard alive past `shutdown()`.
    let state_dir = tempfile::tempdir().expect("failed to create temp state dir");
    std::env::set_var("WOLF_STATE_DIR", state_dir.path());

    // A fresh temp cwd for nvim's launch, kept alive until after `shutdown()`.
    let tmp_cwd = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Start and attach -----------------------------------------------
    let handle = start_attached(tmp_cwd.path());

    // --- 2. A fresh palette session: static rows, CommandPalette EXCLUDED ----
    let session = handle.command_palette();
    let rows = session.ranked(String::new(), RANKED_MAX);

    let kind_end = wolf_ffi_command_kind_end();
    let palette_kind = wolf_ffi_command_kind(COMMAND_PALETTE_ID.to_string());
    assert!(
        palette_kind < kind_end,
        "wolf_ffi_command_kind({COMMAND_PALETTE_ID:?}) is {palette_kind}, not a command_kind \
         below the end of the values, {kind_end}: the id is unknown, so the exclusion check \
         below would be vacuous"
    );

    // Every command_kind a command holds, but the palette's own, is present as a STATIC row.
    let held = (0..kind_end).filter(|&k| k != palette_kind && !wolf_ffi_command_kind_retired(k));
    for kind in held {
        assert!(
            has_static_command(&rows, kind),
            "ranked(\"\") must include a STATIC row for command_kind {kind}, a value below \
             {kind_end} that the bridge does not record as retired: without one, the palette \
             filters a command other than its own, a command's row carries another kind, or \
             the value is retired and missing from the bridge's record"
        );
    }
    // The palette's own invoking command is EXCLUDED.
    assert!(
        !has_static_command(&rows, palette_kind),
        "ranked(\"\") must EXCLUDE the CommandPalette row (command_kind {palette_kind})"
    );

    // Open Remote Folder…, Sessions…, End Session, Rename Terminal… and Toggle Edit in Place are
    // palette rows under their menu titles.
    for (id, query, title) in [
        (
            "open_remote_folder",
            "remote folder",
            "Open Remote Folder\u{2026}",
        ),
        ("sessions", "sessions", "Sessions\u{2026}"),
        ("end_session", "end session", "End Session"),
        (
            "rename_terminal",
            "rename terminal",
            "Rename Terminal\u{2026}",
        ),
        (
            "toggle_edit_in_place",
            "edit in place",
            "Toggle Edit in Place",
        ),
    ] {
        let kind = wolf_ffi_command_kind(id.to_string());
        assert!(
            kind < kind_end,
            "wolf_ffi_command_kind({id:?}) is {kind}, not a command_kind below the end of the \
             values, {kind_end}: the id is unknown, so the row check below would be vacuous"
        );
        let rows = session.ranked(query.to_string(), RANKED_MAX);
        let row = rows
            .iter()
            .find(|r| r.row_kind() == ROW_KIND_STATIC && r.command_kind() == kind)
            .unwrap_or_else(|| {
                let shown: Vec<String> = rows.iter().map(|r| r.display()).collect();
                panic!(
                    "ranked({query:?}) must hold a STATIC row of command_kind {kind} ({id}); it \
                     holds {shown:?}"
                )
            });
        assert_eq!(
            row.display(),
            title,
            "the STATIC row of {id} (command_kind {kind}) must show the menu item's title; \
             another means the palette and the menu name the command differently"
        );
    }

    // --- 3. add_window -> a SWITCH_WINDOW row with the given index, empty path
    session.add_window(WINDOW_INDEX, WINDOW_CWD.to_string());
    let rows = session.ranked(String::new(), RANKED_MAX);
    let switch = rows
        .iter()
        .find(|r| r.row_kind() == ROW_KIND_SWITCH_WINDOW && r.window_index() == WINDOW_INDEX)
        .expect("a SWITCH_WINDOW row with the added window index must be present");
    assert_eq!(
        switch.path(),
        "",
        "a switch-window row carries no path (only OPEN_RECENT rows do)"
    );
    assert_eq!(
        switch.mru_key(),
        format!("switch_window:{WINDOW_CWD}"),
        "switch-window mru_key is switch_window:<cwd>"
    );

    // --- 4. A `:cd` populates recent_dirs -> an OPEN_RECENT row appears -------
    let dir_a = tempfile::tempdir().expect("failed to create temp chdir target");
    let canonical_a = dir_a
        .path()
        .canonicalize()
        .expect("failed to canonicalize chdir target");
    handle.chdir(dir_a.path().to_string_lossy().into_owned());
    wait_for_cwd(&handle, &canonical_a);
    wait_for_recent_dir(&handle, &canonical_a);

    // Recent-dir candidates are fixed at session construction, so open a FRESH
    // session to observe the new recent dir.
    let session2 = handle.command_palette();
    let rows2 = session2.ranked(String::new(), RANKED_MAX);
    let open_recent = rows2
        .iter()
        .find(|r| r.row_kind() == ROW_KIND_OPEN_RECENT && canonicalize(&r.path()) == canonical_a)
        .expect("an OPEN_RECENT row for the chdir target must be present");
    assert!(
        open_recent.display().starts_with("Open Recent Folder: "),
        "open-recent display should be labeled, got {:?}",
        open_recent.display()
    );
    assert_eq!(
        open_recent.machine(),
        "",
        "a folder of this machine's OPEN_RECENT row names no machine"
    );

    // --- 4b. Another machine's folder: an OPEN_RECENT row naming its machine, the rows in
    // File > Open Recent's order.
    wolf_core::RecentDirs::open(state_dir.path()).record_remote(REMOTE_MACHINE, REMOTE_PATH);
    let menu: Vec<(String, String)> = wolf_ffi::wolf_ffi_recent_folders()
        .iter()
        .map(|folder| (folder.machine(), folder.path()))
        .collect();
    assert_eq!(
        menu.first(),
        Some(&(REMOTE_MACHINE.to_string(), REMOTE_PATH.to_string())),
        "File > Open Recent must list the folder just recorded on {REMOTE_MACHINE} first, as \
         (machine, path); it lists {menu:?}"
    );
    let rows_remote = handle.command_palette().ranked(String::new(), RANKED_MAX);
    let recent: Vec<(String, String)> = rows_remote
        .iter()
        .filter(|r| r.row_kind() == ROW_KIND_OPEN_RECENT)
        .map(|r| (r.machine(), r.path()))
        .collect();
    assert_eq!(
        recent, menu,
        "the palette's OPEN_RECENT rows, as (machine, path), must be File > Open Recent's \
         folders in its order. Only this machine's means the palette reads this machine's \
         folders alone; a machine of \"\" on the remote row that the row lost it"
    );
    let remote = rows_remote
        .iter()
        .find(|r| r.row_kind() == ROW_KIND_OPEN_RECENT && r.machine() == REMOTE_MACHINE)
        .expect("an OPEN_RECENT row naming the remote machine must be present");
    assert_eq!(
        (remote.display(), remote.mru_key()),
        (
            format!("Open Recent Folder: {REMOTE_MACHINE}:{REMOTE_PATH}"),
            format!("open_recent:{REMOTE_MACHINE}:{REMOTE_PATH}")
        ),
        "the remote row must read and record <machine>:<path>, as (display, mru_key)"
    );

    // --- 5. MRU round-trip: the MRU starts empty here, so one recorded key ranks first.
    session2.record(MINIMIZE_MRU_KEY.to_string());
    let session3 = handle.command_palette();
    let rows3 = session3.ranked(String::new(), RANKED_MAX);
    let first = rows3
        .first()
        .expect("ranked(\"\") must return at least the static rows");
    assert_eq!(
        first.mru_key(),
        MINIMIZE_MRU_KEY,
        "the recorded key must float to rank 0 (MRU-first) after a fresh open"
    );
    assert_eq!(
        first.row_kind(),
        ROW_KIND_STATIC,
        "the recorded minimize_window row is a static row"
    );
    let minimize_kind = wolf_ffi_command_kind(MINIMIZE_MRU_KEY.to_string());
    assert_eq!(
        first.command_kind(),
        minimize_kind,
        "the recorded row is Minimize Window (command_kind {minimize_kind})"
    );

    // --- 6. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();

    std::env::remove_var("WOLF_STATE_DIR");
    drop(dir_a);
    drop(tmp_cwd);
    drop(state_dir);
}

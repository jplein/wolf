//! Integration test for the `wolf-ffi` NAVIGATION-HISTORY bridge surface: the six
//! `WolfCoreHandle::history_*` methods and the opaque `FfiHistoryEntry` rows
//! (`display()` / `index()` / `is_current()`) the macOS History menu is built from.
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is modeled on `tests/preview.rs`, reusing
//! `tests/common/mod.rs`.
//!
//! ## Bridge surface
//!
//! The `//crates/wolf-ffi:history` `rust_test` target runs this file under Bazel.
//! The `WolfCoreHandle` methods under test:
//!   * `history_can_back(&self, win: i64) -> bool`
//!   * `history_can_forward(&self, win: i64) -> bool`
//!   * `history_back(&self, win: i64) -> bool`
//!   * `history_forward(&self, win: i64) -> bool`
//!   * `history_jump(&self, win: i64, index: u32) -> bool`
//!   * `history_entries(&self, win: i64) -> Vec<FfiHistoryEntry>`
//!
//! `FfiHistoryEntry { display() -> String, index() -> u32, is_current() -> bool }`
//! is OPAQUE, not a `swift_repr = "struct"`, so a `Vec<FfiHistoryEntry>` is
//! supported.
//!
//! ## The startup buffer is a NAMED `Untitled.md`
//!
//! The anonymous-buffer feature names the startup buffer `<cwd>/Untitled.md`, so
//! every pane's history starts with an `Edit` row for it. These assertions key on
//! the newest-first ROW PREFIX and on relative behavior, never on an absolute
//! stack depth.

mod common;

use std::collections::HashSet;
use std::thread::sleep;
use std::time::Duration;

use common::{
    poll_last, send_ex_command, start_attached, wait_for_current_file, wait_for_nonzero_active_win,
    FLUSH_TIMEOUT,
};
use wolf_ffi::FfiHistoryEntry;

/// How long to let late emits settle before asserting that NOTHING was pushed.
const HISTORY_SETTLE: Duration = Duration::from_secs(2);

/// A window handle nvim will never issue, for the unknown-window contract.
const UNKNOWN_WIN: i64 = 987_654;

/// A stack index far past any real history, for the out-of-range contract.
const OUT_OF_RANGE_INDEX: u32 = 9_999;

/// The `display()` strings of `rows`, in row order (newest-first).
fn displays(rows: &[FfiHistoryEntry]) -> Vec<String> {
    rows.iter().map(FfiHistoryEntry::display).collect()
}

/// Blocks until `predicate` holds on a fresh `history_entries(win)` snapshot,
/// returning it. Panics with `desc` on timeout.
fn wait_for_entries(
    handle: &wolf_ffi::WolfCoreHandle,
    win: i64,
    desc: &str,
    predicate: impl Fn(&[FfiHistoryEntry]) -> bool,
) -> Vec<FfiHistoryEntry> {
    let rows = poll_last(|| handle.history_entries(win), |rows| predicate(rows));
    assert!(
        predicate(&rows),
        "timed out after {FLUSH_TIMEOUT:?} waiting for history_entries({win}) ({desc}); \
         last: {:?}",
        displays(&rows)
    );
    rows
}

/// Types `:e {name}` and blocks until the newest row of `win`'s history is `name`.
///
/// `current_file()` is notified during `:edit`, but the history fold runs on the `wolf_windows`
/// emit, which `vim.schedule` holds back while typed input is pending. An `:e` sent on
/// `current_file()` alone can run before that emit, and the earlier file then never gets a row.
fn edit_and_wait_for_top_row(handle: &wolf_ffi::WolfCoreHandle, win: i64, name: &str) {
    send_ex_command(handle, &format!(":e {name}"));
    wait_for_entries(
        handle,
        win,
        &format!("{name} as the newest row after `:e {name}`; never means the fold missed it"),
        |rows| rows.first().is_some_and(|r| r.display() == name),
    );
}

/// Seeds a fresh temp cwd with `a.md` / `b.md` / `c.md`.
fn seed_three_markdown_files() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    for name in ["a.md", "b.md", "c.md"] {
        std::fs::write(tmp.path().join(name), "# Heading\n\nbody\n")
            .unwrap_or_else(|e| panic!("failed to write {name}: {e}"));
    }
    tmp
}

/// The full happy path over the bridge: the rows follow core (newest-first,
/// exactly one `is_current()`), `history_back` / `history_forward` return `true`
/// and MOVE the pane, and a row's `index()` round-trips through `history_jump`.
#[test]
fn history_bridge_tracks_navigation_back_forward_and_jump() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_three_markdown_files();

    // --- 1. Attach; visit a.md -> b.md -> c.md in the one pane ---------------
    let handle = start_attached(tmp.path());
    let win = wait_for_nonzero_active_win(&handle);

    edit_and_wait_for_top_row(&handle, win, "a.md");
    edit_and_wait_for_top_row(&handle, win, "b.md");
    edit_and_wait_for_top_row(&handle, win, "c.md");

    // --- 2. history_entries mirrors core: newest-first, one checkmark --------
    let rows = wait_for_entries(&handle, win, "c.md / b.md / a.md newest-first", |rows| {
        rows.len() >= 3
            && rows[0].display() == "c.md"
            && rows[1].display() == "b.md"
            && rows[2].display() == "a.md"
    });
    assert_eq!(
        rows.iter().filter(|r| r.is_current()).count(),
        1,
        "exactly one row draws the checkmark: {:?}",
        displays(&rows)
    );
    assert!(
        rows[0].is_current(),
        "the checkmark is on the newest (current) row"
    );
    // Indices are STACK indices: strictly decreasing newest-first, all distinct.
    let idx: Vec<u32> = rows.iter().map(FfiHistoryEntry::index).collect();
    assert!(
        idx.windows(2).all(|w| w[0] > w[1]),
        "row indices are real stack indices, descending newest-first: {idx:?}"
    );
    assert!(
        handle.history_can_back(win),
        "three entries => Back is available"
    );
    assert!(
        !handle.history_can_forward(win),
        "the cursor is at the top => Forward is not"
    );

    // --- 3. history_back returns true AND moves the pane --------------------
    assert!(
        handle.history_back(win),
        "history_back must return true when the pane moved"
    );
    wait_for_current_file(&handle, "b.md");
    sleep(HISTORY_SETTLE);
    assert!(
        handle.history_can_forward(win),
        "the self-caused emit must be ABSORBED, leaving Forward available"
    );
    assert_eq!(
        handle
            .history_entries(win)
            .iter()
            .find(|r| r.is_current())
            .map(FfiHistoryEntry::display),
        Some("b.md".to_string()),
        "the checkmark followed Back"
    );

    // --- 4. history_forward returns true AND moves the pane -----------------
    assert!(handle.history_forward(win), "history_forward must move");
    wait_for_current_file(&handle, "c.md");
    sleep(HISTORY_SETTLE);
    assert!(
        !handle.history_can_forward(win),
        "back at the top => Forward is exhausted"
    );

    // --- 5. A row's index() round-trips through history_jump ----------------
    let rows = handle.history_entries(win);
    let a_index = rows
        .iter()
        .find(|r| r.display() == "a.md")
        .map(FfiHistoryEntry::index)
        .expect("an a.md row must exist");
    assert!(
        handle.history_jump(win, a_index),
        "history_jump to a real row index must return true"
    );
    wait_for_current_file(&handle, "a.md");
    sleep(HISTORY_SETTLE);
    assert_eq!(
        handle
            .history_entries(win)
            .iter()
            .find(|r| r.is_current())
            .map(FfiHistoryEntry::display),
        Some("a.md".to_string()),
        "the checkmark followed the jump"
    );

    // --- 6. Out-of-range jump is a false no-op ------------------------------
    let before = displays(&handle.history_entries(win));
    assert!(
        !handle.history_jump(win, OUT_OF_RANGE_INDEX),
        "an out-of-range index must return false"
    );
    sleep(HISTORY_SETTLE);
    assert_eq!(
        displays(&handle.history_entries(win)),
        before,
        "a rejected jump must leave history untouched"
    );

    handle.shutdown();
    drop(tmp);
}

/// The NEUTRAL-FALLBACK contract every sibling asserts: an unknown window, the
/// terminal DRAWER window, and a SHUT-DOWN core all yield `false` / an empty
/// `Vec` from every history method.
#[test]
fn history_bridge_is_neutral_for_unknown_windows_the_drawer_and_after_shutdown() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_three_markdown_files();

    let handle = start_attached(tmp.path());
    let win = wait_for_nonzero_active_win(&handle);
    edit_and_wait_for_top_row(&handle, win, "a.md");

    // --- 1. An UNKNOWN window handle is neutral -----------------------------
    assert!(
        !handle.history_can_back(UNKNOWN_WIN),
        "an unknown window can never go back"
    );
    assert!(
        !handle.history_can_forward(UNKNOWN_WIN),
        "an unknown window can never go forward"
    );
    assert!(
        !handle.history_back(UNKNOWN_WIN),
        "history_back on an unknown window is a false no-op"
    );
    assert!(
        !handle.history_forward(UNKNOWN_WIN),
        "history_forward on an unknown window is a false no-op"
    );
    assert!(
        !handle.history_jump(UNKNOWN_WIN, 0),
        "history_jump on an unknown window is a false no-op"
    );
    assert!(
        handle.history_entries(UNKNOWN_WIN).is_empty(),
        "an unknown window has no rows"
    );

    // --- 2. The terminal drawer window, a core session's pane, has no history.
    let before: HashSet<i64> = handle.windows().iter().map(|w| w.win()).collect();
    handle.toggle_terminal();
    let drawer_win = poll_last(
        || {
            handle
                .windows()
                .iter()
                .map(|w| w.win())
                .find(|w| *w != 0 && !before.contains(w))
        },
        Option::is_some,
    )
    .unwrap_or(0);
    assert!(
        drawer_win != 0,
        "the terminal drawer must appear as a new window"
    );
    sleep(HISTORY_SETTLE);
    assert!(
        handle.history_entries(drawer_win).is_empty(),
        "the terminal DRAWER is EXCLUDED from history entirely, got {:?}",
        displays(&handle.history_entries(drawer_win))
    );
    assert!(
        !handle.history_can_back(drawer_win),
        "the drawer pane can never go back"
    );
    assert!(
        !handle.history_can_forward(drawer_win),
        "the drawer pane can never go forward"
    );

    // --- 3. A SHUT-DOWN core yields the neutral values ----------------------
    handle.shutdown();
    assert!(
        !handle.history_can_back(win),
        "after shutdown history_can_back() must be the neutral false"
    );
    assert!(
        !handle.history_can_forward(win),
        "after shutdown history_can_forward() must be the neutral false"
    );
    assert!(
        !handle.history_back(win),
        "after shutdown history_back() must be the neutral false"
    );
    assert!(
        !handle.history_forward(win),
        "after shutdown history_forward() must be the neutral false"
    );
    assert!(
        !handle.history_jump(win, 0),
        "after shutdown history_jump() must be the neutral false"
    );
    assert!(
        handle.history_entries(win).is_empty(),
        "after shutdown history_entries() must be the neutral empty vec"
    );

    drop(tmp);
}

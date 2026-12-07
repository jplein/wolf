//! Integration tests for the BOUNDED file-search traversal (the `$HOME`-walk
//! safety net). These exercise a REAL filesystem tree (via `tempfile`) and a
//! REAL, hermetic Neovim (via `WolfCore::start` / `common::require_nvim_bin`) —
//! no mocks, consistent with the project's real-tool / real-nvim policy.
//!
//! This is a SEPARATE test binary from `file_search.rs` on purpose: each test
//! here mutates PROCESS-GLOBAL env vars (`WOLF_SEARCH_MAX_ENTRIES` /
//! `WOLF_SEARCH_BUDGET_MS` / `WOLF_SEARCH_MAX_DEPTH`) that tune the traversal
//! caps. A separate binary is a separate process, so those mutations cannot
//! disturb the 11 existing `file_search.rs` tests (which assume the DEFAULT
//! caps). Within THIS binary the tests still run concurrently, so a
//! module-level [`BOUNDS_ENV_LOCK`] serializes the `{set_var; start_file_search;
//! remove_var}` critical section (the caps are read SYNCHRONOUSLY inside
//! `start_file_search`, so holding the lock across that call is sufficient — no
//! `serial_test` dependency needed).
//!
//! Surface exercised (`files.rs` / `api.rs` `start_file_search`):
//! - `SearchBounds::from_env()` reads the 3 env vars (defaults 50_000 / 5s / 64).
//! - `FileSearchState.truncated: bool` — set true when the walk stops early at
//!   the entry cap or the time budget. A cap-/budget-truncated search STILL sets
//!   `complete = true` (post-loop `!cancel`). Depth pruning does NOT set
//!   `truncated` (it is invisible in the `ignore` API), so the depth test asserts
//!   via ABSENCE of a too-deep file rather than on the flag.
//! - The rescan rule for a truncated session: it lacks files by design, so a
//!   watcher create of an unlisted file re-walks nothing, and only a forced
//!   event (here `FocusGained`) re-walks it.

mod common;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use wolf_core::{FileEntry, FileSearch, WolfCore};

/// Entry cap driven into `WOLF_SEARCH_MAX_ENTRIES` for the entry-cap test, and
/// the value asserted against. Single source of truth (the env var is set from
/// this via `.to_string()`), so the cap and the assertion can never drift.
const ENTRY_CAP: usize = 10;

/// Number of flat `.md` files the entry-cap tests create. Comfortably exceeds
/// [`ENTRY_CAP`], so the walk stops at the cap with files left unlisted.
const FLAT_FILE_COUNT: usize = 100;

/// Number of files the budget test creates. Large enough that ~this many stat
/// syscalls comfortably exceed the 1ms budget, so the walk trips the time budget
/// rather than exhausting the tree.
const LARGE_FILE_COUNT: usize = 2_000;

/// Settle for the truncated-session test's negative assertions: well past the default rescan
/// debounce plus a walk of a tiny tree, as `file_search_rescan.rs`'s `DEBOUNCE_SETTLE` is.
const DEBOUNCE_SETTLE: Duration = Duration::from_millis(1500);

// --- Env serialization -----------------------------------------------------

/// Serializes the `{set_var; start_file_search; remove_var}` critical section
/// across the concurrently-run tests in this binary. The caps are read
/// synchronously inside `start_file_search`, so holding this lock across that
/// single call is sufficient to keep one test's env from leaking into another.
static BOUNDS_ENV_LOCK: Mutex<()> = Mutex::new(());

/// Acquires [`BOUNDS_ENV_LOCK`], recovering from poisoning so a panic in one
/// test does not cascade into spurious failures in the others (we only guard a
/// tiny env-mutation window; the `()` payload has no invariant to protect).
fn lock_env() -> MutexGuard<'static, ()> {
    BOUNDS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

// --- Helpers (copied from `file_search.rs` so this binary is self-contained) -

/// Creates a fresh temp dir to serve as a core `cwd` and returns both the guard
/// (kept alive by the caller) and the CANONICAL path to it. Canonicalized because
/// temp dirs can sit behind symlinks (e.g. macOS `/tmp -> /private/tmp`); the MRU
/// cache canonicalizes internally, so a canonical cwd keeps the traversal root
/// and the relativized `display` strings consistent.
fn temp_cwd() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    let cwd = fs::canonicalize(dir.path()).expect("failed to canonicalize temp cwd");
    (dir, cwd)
}

/// Writes `contents` to `path`, creating parent directories as needed.
fn write_file(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("failed to create parent dir");
    }
    fs::write(path, contents).expect("failed to write file");
}

/// Starts a `WolfCore` rooted at `cwd` (default grid size) and waits for the
/// initial attach/flush so startup never races the test body.
fn start_core_in(cwd: &Path) -> WolfCore {
    let (wake, waiter) = common::wake_channel();
    let core = WolfCore::start(
        common::config_in(
            cwd.to_path_buf(),
            common::DEFAULT_COLS,
            common::DEFAULT_ROWS,
        ),
        wake,
    )
    .expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    // The attach flush (seq 0 -> 1) already landed during WolfCore::start, so use
    // the absolute-threshold initial-flush wait (an advance-based wait would hang).
    waiter.wait_for_initial_flush(&core, common::FLUSH_TIMEOUT);
    core
}

/// A snapshot of a completed search: the collected entries plus the `truncated`
/// flag, both read from the SAME guard as `complete` (so `truncated` reflects the
/// state at the moment the walk finished, not a later re-read).
#[derive(Debug)]
struct SearchResult {
    entries: Vec<FileEntry>,
    truncated: bool,
}

/// Polls `search` until its view reports `complete`, then returns the collected entries and the
/// `truncated` flag.
fn wait_for_search_complete(search: &FileSearch, wakes: &common::FlushWaiter) -> SearchResult {
    common::poll_until(
        wakes,
        "the bounded file search to reach `complete`",
        || {
            let view = search.read();
            view.complete.then(|| SearchResult {
                entries: view.entries.to_vec(),
                truncated: view.truncated,
            })
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the search was complete")
}

/// The set of `display` strings of `entries` (traversal order is nondeterministic,
/// so tests assert on the SET rather than a sequence).
fn displays(entries: &[FileEntry]) -> HashSet<String> {
    entries.iter().map(|e| e.display.clone()).collect()
}

/// A `display` for a nested path, built with the platform separator so the
/// assertions match the relativized `display` strings on every OS.
fn rel(parts: &[&str]) -> String {
    let mut p = PathBuf::new();
    for part in parts {
        p.push(part);
    }
    p.to_string_lossy().into_owned()
}

// --- Tests -----------------------------------------------------------------

/// (1) Entry cap: a tree with far more listable files than the cap streams only
/// up to the cap, then STOPS — marking the search both `complete` (the walk ended
/// cleanly, not cancelled) and `truncated` (it did not exhaust the tree).
#[test]
fn entry_cap_truncates_and_completes() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    // Flat tree of empty `.md` files, comfortably over the cap. The MRU is empty
    // (fresh cwd), so the synchronous seed cannot pad the entry count.
    for i in 0..FLAT_FILE_COUNT {
        write_file(&cwd.join(format!("f_{i:04}.md")), "x");
    }

    let core = start_core_in(&cwd);
    let (wake, wakes) = common::wake_channel();

    // Set the cap, start the search (which reads it synchronously), then clear it
    // — all under the env lock so a concurrent test's caps can't leak in.
    let search = {
        let _env = lock_env();
        std::env::set_var("WOLF_SEARCH_MAX_ENTRIES", ENTRY_CAP.to_string());
        let s = core.start_file_search(wake);
        std::env::remove_var("WOLF_SEARCH_MAX_ENTRIES");
        s
    };

    let result = wait_for_search_complete(&search, &wakes);

    assert!(
        result.truncated,
        "hitting the entry cap must mark the search truncated; got {} entries",
        result.entries.len()
    );
    // The walk stops at the cap whether or not it has published yet, so it never lists past it.
    assert!(
        result.entries.len() <= ENTRY_CAP,
        "streaming must stop at (or very near) the cap {ENTRY_CAP}; got {}",
        result.entries.len()
    );
    assert!(
        !result.entries.is_empty(),
        "the capped search should still have streamed at least one entry"
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

/// (2) Max depth: files deeper than the cap are pruned. Depth pruning is SILENT
/// (invisible in the `ignore` API), so this asserts via the ABSENCE of a too-deep
/// file rather than on `truncated`.
///
/// Depth convention (matching `WalkBuilder::max_depth`): the root is depth 0, so a
/// file directly in the root is depth 1. With `WOLF_SEARCH_MAX_DEPTH=2`:
/// - `top.md`        -> depth 1 -> KEPT
/// - `a/mid.md`      -> depth 2 -> KEPT
/// - `a/b/c/deep.md` -> depth 4 -> PRUNED
#[test]
fn max_depth_prunes_deep_files() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    write_file(&cwd.join("top.md"), "t");
    write_file(&cwd.join("a").join("mid.md"), "m");
    write_file(&cwd.join("a").join("b").join("c").join("deep.md"), "d");

    let core = start_core_in(&cwd);
    let (wake, wakes) = common::wake_channel();

    let search = {
        let _env = lock_env();
        std::env::set_var("WOLF_SEARCH_MAX_DEPTH", "2");
        let s = core.start_file_search(wake);
        std::env::remove_var("WOLF_SEARCH_MAX_DEPTH");
        s
    };

    let result = wait_for_search_complete(&search, &wakes);
    let set = displays(&result.entries);

    assert!(
        set.contains("top.md"),
        "a depth-1 file must be listed under max_depth=2; got {set:?}"
    );
    assert!(
        set.contains(&rel(&["a", "mid.md"])),
        "a depth-2 file must be listed under max_depth=2; got {set:?}"
    );
    assert!(
        !set.contains(&rel(&["a", "b", "c", "deep.md"])),
        "a depth-4 file must be pruned under max_depth=2; got {set:?}"
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

/// (3) Wall-clock budget: with a 1ms budget over a large tree, the walk trips the
/// time budget long before exhausting the tree — so the search ends `complete`
/// (clean, not cancelled) AND `truncated`, and does so within the poll timeout.
///
/// Deliberately LOOSE: no exact entry count is asserted (that would be timing-
/// dependent and flaky). If this ever proves timing-flaky, the fix is to enlarge
/// the tree (more stat syscalls -> the 1ms budget trips even more reliably); the
/// entry-cap test above already covers the same "break out of the walk early"
/// path deterministically, so this test can be dropped if it can't be made stable.
#[test]
fn budget_truncates_quickly() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    for i in 0..LARGE_FILE_COUNT {
        write_file(&cwd.join(format!("f_{i:05}.md")), "x");
    }

    let core = start_core_in(&cwd);
    let (wake, wakes) = common::wake_channel();

    let search = {
        let _env = lock_env();
        std::env::set_var("WOLF_SEARCH_BUDGET_MS", "1");
        let s = core.start_file_search(wake);
        std::env::remove_var("WOLF_SEARCH_BUDGET_MS");
        s
    };

    // Load-bearing: this RETURNS within `FLUSH_TIMEOUT` (`common::poll_until` panics otherwise),
    // proving the budget actually stops the walk.
    let result = wait_for_search_complete(&search, &wakes);

    assert!(
        result.truncated,
        "tripping the time budget must mark the search truncated; got {} entries",
        result.entries.len()
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

/// (4) A truncated session lacks files by design, so a file created outside Neovim, which the
/// watcher reports as a plain create, re-walks nothing; a forced event, the UI regaining focus,
/// re-walks it.
///
/// The tree is primed first: after the walk, `bulk/` goes into `.git/info/exclude`, an edit the
/// watcher drops, so any re-walk lists `fresh.md` alone, untruncated, and bumps `version`.
/// Without the prime a re-walk could reproduce the truncated listing and bump nothing.
///
/// NEGATIVE-ASSERTION TIMING: the case sleeps [`DEBOUNCE_SETTLE`] after the create and then
/// samples, as `file_search_rescan.rs`'s negative cases do.
#[test]
fn truncated_listing_rescans_only_on_a_forced_event() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();
    for i in 0..FLAT_FILE_COUNT {
        write_file(&cwd.join("bulk").join(format!("f_{i:04}.md")), "x");
    }
    write_file(&cwd.join(".git").join("info").join("exclude"), "");

    let core = start_core_in(&cwd);
    let (wake, wakes) = common::wake_channel();
    let search = {
        let _env = lock_env();
        std::env::set_var("WOLF_SEARCH_MAX_ENTRIES", ENTRY_CAP.to_string());
        let s = core.start_file_search(wake);
        std::env::remove_var("WOLF_SEARCH_MAX_ENTRIES");
        s
    };

    let result = wait_for_search_complete(&search, &wakes);
    assert!(
        result.truncated && result.entries.len() <= ENTRY_CAP,
        "premise: {} files under a cap of {ENTRY_CAP} must end truncated with at most the cap \
         listed; got truncated={} with {} entries",
        FLAT_FILE_COUNT,
        result.truncated,
        result.entries.len()
    );
    // Lets the catch-up a new watch forwards drain before the tree changes.
    std::thread::sleep(DEBOUNCE_SETTLE);

    let before_prime = search.read().version;
    fs::write(cwd.join(".git").join("info").join("exclude"), "bulk/\n")
        .expect("failed to write .git/info/exclude");
    std::thread::sleep(DEBOUNCE_SETTLE);
    let v0 = search.read().version;
    assert_eq!(
        v0, before_prime,
        "premise: an edit under `.git` must reach no rescan (the watcher drops `.git` events); \
         version was {before_prime} before the prime and is {v0} after it"
    );

    write_file(&cwd.join("fresh.md"), "f");
    std::thread::sleep(DEBOUNCE_SETTLE);
    {
        let view = search.read();
        let listed = displays(&view.entries);
        assert_eq!(
            view.version,
            v0,
            "a watcher create of an unlisted file must not re-walk a truncated session; version \
             was {v0} before the create and is {} after it, so a re-walk swapped the listing \
             (fresh.md listed: {})",
            view.version,
            listed.contains("fresh.md")
        );
        assert!(
            !listed.contains("fresh.md"),
            "fresh.md is listed with version unchanged at {v0}, so something listed it without a \
             swap; got {listed:?}"
        );
    }

    core.set_ui_focus(false);
    core.set_ui_focus(true);
    let after = common::poll_until(
        &wakes,
        "fresh.md to be listed after the focus edge (a timeout means the forced FocusGained \
         event did not re-walk the truncated session)",
        || {
            let view = search.read();
            let listed = displays(&view.entries);
            (view.version, view.truncated, listed)
        },
        |(_, _, listed)| listed.contains("fresh.md"),
    );

    let (version, truncated, listed) = after;
    assert!(
        version > v0,
        "the forced re-walk must bump version past {v0}; got {version}"
    );
    assert!(
        !truncated,
        "the forced re-walk lists fresh.md alone, under the cap, so the session must stop being \
         truncated; got truncated=true with {listed:?}"
    );
    let bulk: Vec<&String> = listed
        .iter()
        .filter(|d| Path::new(d.as_str()).starts_with("bulk"))
        .collect();
    assert!(
        bulk.is_empty(),
        "bulk/ is excluded after the prime, so a re-walk lists none of it; these are listed, so \
         the listing is not the forced re-walk's: {bulk:?}"
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

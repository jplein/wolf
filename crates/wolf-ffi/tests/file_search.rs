//! Integration test for the `wolf-ffi` file-search bridge surface.
//!
//! This drives the RUST half of the swift-bridge file-search surface against a
//! REAL, hermetic Neovim — NO mocks, per the project testing policy. It is the
//! sibling of `bridge_smoke.rs` (same staging,
//! reusing `tests/common/mod.rs`) but exercises the picker surface:
//!
//!   * `WolfCoreHandle::start_file_search() -> FfiFileSearch`
//!   * `FfiFileSearch::ranked(query: String, max: usize) -> Vec<FfiFileEntry>`
//!   * `FfiFileEntry::display() -> String` / `FfiFileEntry::path() -> String`
//!   * `WolfCoreHandle::open(path: String)`
//!
//! A case that records a recent file does so in `wolf_core::MruStore` at
//! `wolf_test_support::hermetic_state_dir()`, the state dir the core reads.
//!
//! ## What this asserts (and what it does NOT)
//!
//! The strong assertion is `ranked` correctness: a freshly seeded cwd streams its
//! files in, `display()` is the relative filename, `path()` is absolute and under
//! the cwd, and a filtering query ranks the matching file first. `open` is
//! asserted only at the round-trip-survives level: we issue `open(path)` and
//! confirm the core stays responsive (`read_frame` keeps returning a sane frame
//! and does not panic). We CANNOT assert the exact opened buffer name here:
//! `FfiFrame` has no `current_file` accessor.

mod common;

use std::path::Path;

use common::{poll_last, start_core};
use wolf_core::MruStore;

/// Maximum ranked rows requested from `ranked` — mirrors the picker's
/// `PICKER_MAX_ROWS` (well above the two seeded files).
const MAX_RESULTS: usize = 200;

/// The seeded files placed in the temp cwd. Both are top-level, so each file's
/// `display()` must equal its bare filename.
const FILE_ALPHA: &str = "alpha.md";
const FILE_BETA: &str = "beta.md";

/// Number of nested package directories seeded for the large-tree bounding test.
const LARGE_DIR_COUNT: usize = 50;

/// Files placed under each package dir's `src/` in the large-tree test.
const LARGE_FILES_PER_DIR: usize = 100;

/// Of `LARGE_FILES_PER_DIR`, how many are `alphaNNNN.md` (matchable by "alpha").
/// Across `LARGE_DIR_COUNT` dirs this is `LARGE_DIR_COUNT * LARGE_ALPHA_PER_DIR`
/// = 500 alpha files, plus the root `alpha.md` — comfortably more than
/// `MAX_RESULTS`, so bounding to `MAX_RESULTS` rows is observable.
const LARGE_ALPHA_PER_DIR: usize = 10;

/// Returns true iff `needle` is an ASCII-case-insensitive SUBSEQUENCE of
/// `haystack` (the same match relation `rank_matches` uses to keep an entry).
fn is_ci_subsequence(needle: &str, haystack: &str) -> bool {
    let mut hay = haystack.chars();
    for nc in needle.chars() {
        let target = nc.to_ascii_lowercase();
        loop {
            match hay.next() {
                Some(hc) if hc.to_ascii_lowercase() == target => break,
                Some(_) => {}
                None => return false,
            }
        }
    }
    true
}

#[test]
fn file_search_ranks_and_opens() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let init_lua = common::init_lua_path();

    // Seed a temp cwd for the search. It is nvim's working dir and search root, so `tmp` stays
    // alive until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join(FILE_ALPHA), "# alpha\n").expect("failed to seed alpha.md");
    std::fs::write(tmp.path().join(FILE_BETA), "# beta\n").expect("failed to seed beta.md");

    // Canonicalize for path assertions: a macOS temp dir under `/var` resolves to `/private/var`,
    // and wolf-core may report either form.
    let canonical_cwd = tmp
        .path()
        .canonicalize()
        .expect("failed to canonicalize temp cwd");

    let handle = start_core(&init_lua, tmp.path());

    let search = handle.start_file_search();

    // --- ranked("") streams in from a background worker: poll until both seeded files appear.
    let displays: Vec<String> = poll_last(
        || {
            search
                .ranked(String::new(), MAX_RESULTS)
                .iter()
                .map(|e| e.display())
                .collect()
        },
        |displays: &Vec<String>| {
            displays.iter().any(|d| d == FILE_ALPHA) && displays.iter().any(|d| d == FILE_BETA)
        },
    );
    assert!(
        displays.iter().any(|d| d == FILE_ALPHA),
        "empty-query results should eventually contain {FILE_ALPHA:?} (got {displays:?})"
    );
    assert!(
        displays.iter().any(|d| d == FILE_BETA),
        "empty-query results should eventually contain {FILE_BETA:?} (got {displays:?})"
    );

    // --- per-entry shape: display() relative, path() absolute + under cwd ----
    let entries = search.ranked(String::new(), MAX_RESULTS);
    assert!(
        !entries.is_empty(),
        "ranked(\"\") should be non-empty after the files have streamed in"
    );
    for entry in &entries {
        let display = entry.display();
        let path = entry.path();
        let path_buf = Path::new(&path);

        assert!(
            path_buf.is_absolute(),
            "path() should be absolute (entry display={display:?}, path={path:?})"
        );
        // The path's final component is the relative display for a top-level file.
        assert!(
            path.ends_with(display.as_str()),
            "path() should end with its display() relative name \
             (display={display:?}, path={path:?})"
        );
        // Robust against the macOS /var -> /private/var symlink: compare the
        // canonicalized path against the canonicalized cwd.
        let canonical_entry = path_buf
            .canonicalize()
            .expect("each ranked entry's path should exist on disk");
        assert!(
            canonical_entry.starts_with(&canonical_cwd),
            "path() should live under the search cwd \
             (path={canonical_entry:?}, cwd={canonical_cwd:?})"
        );
    }

    // --- filtering query ranks the matching file first: "alpha" matches alpha.md but not
    // beta.md, which has no a-l-p-h-a subsequence.
    let filtered = search.ranked("alpha".to_string(), MAX_RESULTS);
    let filtered_displays: Vec<String> = filtered.iter().map(|e| e.display()).collect();
    assert!(
        filtered_displays.iter().any(|d| d == FILE_ALPHA),
        "ranked(\"alpha\") should contain {FILE_ALPHA:?} (got {filtered_displays:?})"
    );
    assert_eq!(
        filtered_displays.first().map(String::as_str),
        Some(FILE_ALPHA),
        "ranked(\"alpha\") should rank {FILE_ALPHA:?} first (got {filtered_displays:?})"
    );

    // --- open(path) round-trips without panic and the core keeps producing sane frames.
    // `FfiFrame` has no `current_file` accessor, so the opened buffer name is not asserted.
    let alpha_path = entries
        .iter()
        .find(|e| e.display() == FILE_ALPHA)
        .map(|e| e.path())
        .expect("alpha entry should be present in the empty-query results");
    handle.open(alpha_path);

    let frame = poll_last(
        || handle.read_frame(),
        |frame| frame.cols() > 0 && frame.rows() > 0,
    );
    assert!(
        frame.cols() > 0,
        "core should stay responsive after open() (frame cols, got {})",
        frame.cols()
    );
    assert!(
        frame.rows() > 0,
        "core should stay responsive after open() (frame rows, got {})",
        frame.rows()
    );

    // --- Shutdown: clean teardown --------------------------------------------
    handle.shutdown();

    // Explicitly clean up the temp cwd now that the
    // session is fully torn down.
    drop(search);
    drop(tmp);
}

/// A LARGE, real-traversal check that `ranked` BOUNDS its output to `max` rows
/// even when far more than `max` entries match the query (the picker
/// performance-fix contract).
///
/// Seeds a temp cwd with a big nested tree (`LARGE_DIR_COUNT` package dirs, each
/// with `LARGE_FILES_PER_DIR` files under `src/`), of which
/// `LARGE_DIR_COUNT * LARGE_ALPHA_PER_DIR` = 500 carry a matchable `alphaNNNN.md`
/// name, plus one exact-best `alpha.md` at the root (501 total "alpha" matches,
/// well above `MAX_RESULTS`). No mocks — a genuine background traversal streams
/// the files in. Asserts:
///   * `ranked("alpha", MAX_RESULTS)` returns EXACTLY `MAX_RESULTS` rows (bounded,
///     even though > `MAX_RESULTS` match), and
///   * the root `alpha.md` (match_start 0, top score) ranks FIRST, and
///   * every returned display contains an `a-l-p-h-a` subsequence (all survivors
///     are genuine matches).
///
/// Follows the same poll-until-streamed machinery as
/// `file_search_ranks_and_opens`.
#[test]
fn file_search_bounds_large_tree() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let init_lua = common::init_lua_path();

    // Seed a fresh temp cwd with a large nested tree.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // Root "alpha.md" matches contiguously from position 0, so it outranks every nested
    // "alphaNNNN.md", whose match begins deeper in the display.
    std::fs::write(tmp.path().join(FILE_ALPHA), "# alpha\n").expect("failed to seed root alpha.md");

    let mut alpha_seq = 0usize;
    for dir_idx in 0..LARGE_DIR_COUNT {
        let src_dir = tmp.path().join(format!("pkg{dir_idx:03}")).join("src");
        std::fs::create_dir_all(&src_dir).expect("failed to create nested src dir");
        for file_idx in 0..LARGE_FILES_PER_DIR {
            if file_idx < LARGE_ALPHA_PER_DIR {
                // A matchable "alpha" file.
                let name = format!("alpha{alpha_seq:04}.md");
                std::fs::write(src_dir.join(&name), "x\n").expect("failed to seed alpha file");
                alpha_seq += 1;
            } else {
                // Filler that does NOT contain an a-l-p-h-a subsequence.
                let name = format!("file{file_idx:04}.txt");
                std::fs::write(src_dir.join(&name), "x\n").expect("failed to seed filler file");
            }
        }
    }

    let handle = start_core(&init_lua, tmp.path());

    let search = handle.start_file_search();

    // Poll until enough of the tree has streamed in that "alpha" fills the whole
    // bounded window AND the root alpha.md (the best match) is present and first.
    let filtered: Vec<String> = poll_last(
        || {
            search
                .ranked("alpha".to_string(), MAX_RESULTS)
                .iter()
                .map(|e| e.display())
                .collect()
        },
        |filtered: &Vec<String>| {
            let full_window = filtered.len() >= MAX_RESULTS;
            let best_first = filtered.first().map(String::as_str) == Some(FILE_ALPHA);
            full_window && best_first
        },
    );

    // Bounding: exactly MAX_RESULTS rows even though 501 files match "alpha".
    assert_eq!(
        filtered.len(),
        MAX_RESULTS,
        "ranked(\"alpha\", {MAX_RESULTS}) must be BOUNDED to exactly {MAX_RESULTS} rows \
         even though more than {MAX_RESULTS} files match (got {})",
        filtered.len()
    );

    // The exact-best root alpha.md ranks first.
    assert_eq!(
        filtered.first().map(String::as_str),
        Some(FILE_ALPHA),
        "ranked(\"alpha\") must rank the root {FILE_ALPHA:?} first (got {:?})",
        filtered.first()
    );

    // Every returned display is a genuine a-l-p-h-a subsequence match.
    for display in &filtered {
        assert!(
            is_ci_subsequence("alpha", display),
            "every bounded result must contain an a-l-p-h-a subsequence, but {display:?} does not"
        );
    }

    handle.shutdown();
    drop(search);
    drop(tmp);
}

/// `ranked` puts a recently-opened file first, for the empty query and for a query
/// another file matches better.
///
/// `beta.md` is recorded in the recent files of the cwd before the core starts, in the
/// store at the state dir the test process points the core at. For `"a"`, `alpha.md`
/// matches at its start and `beta.md` only at its end, so by score alone `alpha.md` leads:
/// only the rank puts `beta.md` first. The empty query discriminates too: the list is in path
/// order, which puts `alpha.md` first, so again only the rank puts `beta.md` first.
#[test]
fn file_search_ranks_a_recent_file_first() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let init_lua = common::init_lua_path();
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let cwd = tmp
        .path()
        .canonicalize()
        .expect("failed to canonicalize temp cwd");
    std::fs::write(cwd.join(FILE_ALPHA), "# alpha\n").expect("failed to seed alpha.md");
    std::fs::write(cwd.join(FILE_BETA), "# beta\n").expect("failed to seed beta.md");

    let store = MruStore::open(&wolf_test_support::hermetic_state_dir());
    store.record(&cwd, &cwd.join(FILE_BETA));
    let stored: Vec<String> = store.recent(&cwd).into_iter().map(|e| e.display).collect();
    assert_eq!(
        stored,
        vec![FILE_BETA.to_owned()],
        "premise: the recent files of the cwd, read back from the store before the core \
         starts, as displays; anything but [{FILE_BETA:?}] is a record that did not land"
    );

    let handle = start_core(&init_lua, &cwd);
    let search = handle.start_file_search();

    let ranked_displays = |query: &str| -> Vec<String> {
        search
            .ranked(query.to_owned(), MAX_RESULTS)
            .iter()
            .map(|e| e.display())
            .collect()
    };
    let listed = poll_last(
        || ranked_displays(""),
        |displays: &Vec<String>| {
            displays.iter().any(|d| d == FILE_ALPHA) && displays.iter().any(|d| d == FILE_BETA)
        },
    );
    assert!(
        listed.iter().any(|d| d == FILE_ALPHA) && listed.iter().any(|d| d == FILE_BETA),
        "ranked(\"\") must list both {FILE_ALPHA:?} and {FILE_BETA:?} once the search has \
         streamed in (got {listed:?})"
    );

    let empty = ranked_displays("");
    assert_eq!(
        empty.first().map(String::as_str),
        Some(FILE_BETA),
        "ranked(\"\") must put the recent {FILE_BETA:?} first (got {empty:?})"
    );
    let query = ranked_displays("a");
    assert_eq!(
        query,
        vec![FILE_BETA.to_owned(), FILE_ALPHA.to_owned()],
        "ranked(\"a\") must put the recent {FILE_BETA:?} before {FILE_ALPHA:?}, which \
         outscores it (got {query:?}); [{FILE_ALPHA:?}, {FILE_BETA:?}] is the order by score \
         alone"
    );

    handle.shutdown();
    drop(search);
    drop(tmp);
}

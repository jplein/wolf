//! A file search keeps its entries in byte order of `display` in every version it publishes, the
//! recent-files seed and each batch of the first listing included, and the empty query puts the
//! recent files first, then the rest in that order
//! (`specs/project-files.md#5-one-list-for-the-picker-and-the-sidebar`). `file_search_git.rs`'s
//! G11 covers the order under the git rule.
//!
//! Each case runs in process and, as `<name>_through_server`, on a session client
//! (`crates/wolf-core/tests/README.md`, Conventions). It polls its search until `complete`,
//! checking the order at every version it reads, so a version the first listing publishes on its
//! way counts too.
//!
//! The binary owns `WOLF_FS_WATCH`: every case sets it to `0` before its core or server starts,
//! so no watcher event lists the project again while a case reads it.
//!
//! ## Premises about the components
//!
//! - The walk does not meet a directory's files in byte order on either worker's temp file
//!   system, so a walk whose listing is not sorted fails O1's literal order. Measured with
//!   `ls -f` on O1's fixture, created in the order of [`WALK_FILES`]: APFS under the macOS
//!   worker's `TMPDIR` gives `alpha.md 0.md m.md a a-b.md Zeta.md m a.md`, and the Linux
//!   worker's overlayfs `/tmp` gives `a-b.md 0.md alpha.md a.md m a m.md Zeta.md`.
//! - The recent files `MruStore::recent` gives are most recent first, so recording `Zeta.md`
//!   then `m.md` makes `m.md` the most recent; O2 checks that before its core starts.
//!
//! | ID | Test |
//! | --- | --- |
//! | O1 | [`the_walk_lists_in_byte_order`] |
//! | O1s | [`the_walk_lists_in_byte_order_through_server`] |
//! | O2 | [`the_seed_is_in_byte_order_and_leads_the_empty_query`] |
//! | O2s | [`the_seed_is_in_byte_order_and_leads_the_empty_query_through_server`] |

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{start_core_at, start_served_at, FlushWaiter};
use wolf_core::{rank_matches_top_n, CoreApi, FileEntry, FileSearch, MruRanks, MruStore};

/// How long a search of a small project gets to reach `complete`.
const LISTING_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the poll waits for a wake before it reads the search again.
const WAKE_POLL: Duration = Duration::from_millis(5);

/// O1's files, in the order the case creates them, which is not their byte order.
const WALK_FILES: [&str; 8] = [
    "m.md", "a/x.md", "Zeta.md", "m/z.md", "0.md", "alpha.md", "a-b.md", "a.md",
];

/// O1's files in byte order: neither the order that ignores case, which puts `Zeta.md` last, nor
/// the order of path components, which puts `a/x.md` before `a-b.md` and `a.md`.
const WALK_ORDER: [&str; 8] = [
    "0.md", "Zeta.md", "a-b.md", "a.md", "a/x.md", "alpha.md", "m.md", "m/z.md",
];

/// O2's files, in byte order.
const SEEDED_FILES: [&str; 4] = ["Zeta.md", "a.md", "m.md", "z.md"];

/// What a case read of its search at `complete`.
struct Complete {
    /// The entries, in the search's order.
    entries: Vec<FileEntry>,
    /// The search's ranks.
    ranks: MruRanks,
    /// Whether the listing stopped at a cap.
    truncated: bool,
}

/// Sets `WOLF_FS_WATCH=0` for the binary and makes a fresh canonical cwd outside any repository.
fn project() -> (tempfile::TempDir, PathBuf) {
    std::env::set_var("WOLF_FS_WATCH", "0");
    let dir = tempfile::tempdir().expect("failed to create the project dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the project dir");
    (dir, cwd)
}

/// Writes each of `files` under `cwd`, in order, creating its parent directories.
fn write_files(cwd: &Path, files: &[&str]) {
    for file in files {
        let path = cwd.join(file);
        std::fs::create_dir_all(path.parent().expect("a project file has a parent"))
            .expect("failed to create a project file's dir");
        std::fs::write(&path, format!("# {file}\n")).expect("failed to write a project file");
    }
}

/// The displays of `entries`, in order.
fn displays_of(entries: &[FileEntry]) -> Vec<String> {
    entries.iter().map(|e| e.display.clone()).collect()
}

/// `None` when the displays of `entries` strictly ascend in byte order; otherwise the first pair
/// out of order, with its position.
fn order_break(entries: &[FileEntry]) -> Option<String> {
    entries.windows(2).enumerate().find_map(|(i, pair)| {
        (pair[0].display.as_bytes() >= pair[1].display.as_bytes()).then(|| {
            format!(
                "{:?} at {i} is not below {:?} at {}",
                pair[0].display,
                pair[1].display,
                i + 1
            )
        })
    })
}

/// Starts a file search on `core` and polls it until `complete`, asserting at each version it
/// reads that the displays strictly ascend in byte order.
fn list_in_order<C: CoreApi>(core: &C) -> Complete {
    let (wake, wakes) = common::wake_channel();
    let search: FileSearch = core.start_file_search(wake);
    let deadline = Instant::now() + LISTING_TIMEOUT;
    let mut checked: Vec<(u64, usize)> = Vec::new();
    loop {
        let (version, complete, truncated, entries, ranks) = {
            let view = search.read();
            (
                view.version,
                view.complete,
                view.truncated,
                view.entries.clone(),
                view.ranks.clone(),
            )
        };
        if checked.last().map(|(v, _)| *v) != Some(version) {
            let unordered = order_break(&entries);
            assert!(
                unordered.is_none(),
                "version {version} (complete={complete}) of the search holds displays that do \
                 not strictly ascend in byte order: {}; its displays are {:?}; the versions \
                 checked before it, as (version, entries), are {checked:?}",
                unordered.unwrap_or_default(),
                displays_of(&entries)
            );
            checked.push((version, entries.len()));
        }
        if complete {
            return Complete {
                entries,
                ranks,
                truncated,
            };
        }
        assert!(
            Instant::now() < deadline,
            "the file search did not reach `complete` within {LISTING_TIMEOUT:?}; the versions \
             checked, as (version, entries), are {checked:?}"
        );
        let _ = wakes.wait_for_wake(WAKE_POLL);
    }
}

// --- O1 --------------------------------------------------------------------------------------

/// O1's body: a walk outside any repository, of files created out of byte order.
fn walk_order_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, cwd) = project();
    write_files(&cwd, &WALK_FILES);

    let (core, _waiter) = start(cwd.clone());
    let listed = list_in_order(&core);
    assert!(
        !listed.truncated,
        "premise: a walk of {} files stops at no cap, so the search must not be `truncated`",
        WALK_FILES.len()
    );
    assert_eq!(
        displays_of(&listed.entries),
        WALK_ORDER,
        "the complete walk's displays (left) must be the project's files in byte order (right). \
         The order the files were created in, or `Zeta.md` last, is a listing that is not sorted \
         byte-wise"
    );
    for entry in &listed.entries {
        assert_eq!(
            entry.path,
            cwd.join(&entry.display),
            "an entry's path (left) must be the cwd joined with its display {:?} (right)",
            entry.display
        );
    }
    core.shutdown().expect("shutdown should be Ok");
}

/// O1. A walk lists in byte order of the displays, whatever order the file system gives.
#[test]
fn the_walk_lists_in_byte_order() {
    walk_order_case(start_core_at);
}

/// O1s. O1 through a session server.
#[test]
fn the_walk_lists_in_byte_order_through_server() {
    walk_order_case(start_served_at);
}

// --- O2 --------------------------------------------------------------------------------------

/// O2's body: two recent files, recorded so that the most recent sorts after the other, seed the
/// search, which keeps them in byte order, and the empty query ranks them first.
fn seed_order_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, cwd) = project();
    write_files(&cwd, &SEEDED_FILES);
    {
        let store = MruStore::open(&common::hermetic_state_dir());
        store.record(&cwd, &cwd.join("Zeta.md"));
        store.record(&cwd, &cwd.join("m.md"));
        assert_eq!(
            displays_of(&store.recent(&cwd)),
            ["m.md", "Zeta.md"],
            "premise: the recent files of the cwd (left) must be m.md, then Zeta.md, the order \
             the search's seed takes, most recent first; an empty left is a write that did not \
             land"
        );
    }

    let (core, _waiter) = start(cwd);
    let listed = list_in_order(&core);
    assert_eq!(
        displays_of(&listed.entries),
        SEEDED_FILES,
        "the complete search's displays (left) must be the project's files in byte order (right)"
    );
    let empty_query: Vec<String> = rank_matches_top_n("", &listed.entries, &listed.ranks, 4)
        .iter()
        .map(|m| listed.entries[m.index].display.clone())
        .collect();
    assert_eq!(
        empty_query,
        ["m.md", "Zeta.md", "a.md", "z.md"],
        "the empty query's rows (left) over the search's entries and ranks {:?} must be the \
         recent files, most recent first, then the rest in the list's order (right). `Zeta.md` \
         first is ranks that follow the list's first positions rather than the recent files",
        listed.ranks
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// O2. The recent-files seed is in byte order, and the empty query puts the recent files first,
/// most recent first, then the rest in the list's order.
#[test]
fn the_seed_is_in_byte_order_and_leads_the_empty_query() {
    seed_order_case(start_core_at);
}

/// O2s. O2 through a session server.
#[test]
fn the_seed_is_in_byte_order_and_leads_the_empty_query_through_server() {
    seed_order_case(start_served_at);
}

//! Integration tests for when a live file search publishes: the walk's flush timer, the tree
//! index published with each version, and the rescan debounce's trailing edge and its cap.
//! They drive a real, hermetic Neovim and a real temp tree, with no mocks.
//!
//! Surface exercised:
//! - `WOLF_SEARCH_FLUSH_MS`, read by `WolfCore::start_file_search`: how long the walk gathers
//!   entries before it publishes them as a new `version`.
//! - `FileSearchState::tree`: the tree index of `entries`, published with every version, the
//!   initial walk's and a rescan's swap alike, and `TreeIndex::rel_path_for`. A rescan that
//!   removes and adds files applies its change to the index, sharing the directories it leaves
//!   untouched with the version before.
//! - `FileSearchState::entries`: in byte order of `display` at every version, the initial walk's
//!   and a rescan's swap alike (`specs/project-files.md#5-one-list-for-the-picker-and-the-sidebar`).
//! - `WOLF_RESCAN_DEBOUNCE_MS`, read by `WolfCore::start`: a burst of `wolf_fs_changed` events is
//!   decided once it has been quiet for the window, and no later than
//!   `wolf_core::files::RESCAN_MAX_WAIT_WINDOWS` windows after its first event.
//!
//! This is its own binary because those two variables are process-global. Every case starts its
//! core through [`start_core_for`] and its search through [`start_listing`], which set or clear
//! the variable under [`PUBLISH_ENV_LOCK`]; a direct start could read a value a parallel case set.
//!
//! [`start_listing`] starts every session with `WOLF_FS_WATCH=0`, so the filesystem watcher is
//! off, and a case that needs a rescan asks for one with a `FocusGained` edge through
//! `WolfCore::set_ui_focus`. The timing the cases assert is then the registry's alone: FSEvents
//! can hold a watcher's events for many seconds and deliver them out of order, which would split
//! a burst or stretch a bound (notes/crates-wolf-core-tests-decisions.md#fsevents-timing).

mod common;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use wolf_core::files::RESCAN_MAX_WAIT_WINDOWS;
use wolf_core::tree::TreeNode;
use wolf_core::{FileEntry, FileSearch, WakeFn, WolfCore};

/// The `version` a session starts at, before its walk publishes anything
/// (`FileSearchState::seeded`). Each publish adds one.
const SEEDED_VERSION: u64 = 1;

/// Files in the tree the flush and index cases walk, the size `file_search_bounds.rs`'s budget
/// case trusts to outlast a 1 ms budget.
const TREE_FILE_COUNT: usize = 2_000;

/// A flush interval no walk of [`TREE_FILE_COUNT`] files reaches, in milliseconds.
const LONG_FLUSH_MS: u64 = 600_000;

/// A flush interval every walk of [`TREE_FILE_COUNT`] files outlasts many times over.
const SHORT_FLUSH_MS: u64 = 1;

/// Upper bound for a walk to complete, or for a rescan to list or drop a file.
const LISTING_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the index case waits for a wake before it reads the session again.
const WALK_POLL: Duration = Duration::from_millis(5);

/// The rescan debounce of the burst case, in milliseconds.
const BURST_DEBOUNCE_MS: u64 = 1000;

/// Files the burst case creates, one every [`BURST_GAP`].
const BURST_FILES: usize = 16;

/// The gap between two creates of the burst, well inside [`BURST_DEBOUNCE_MS`].
const BURST_GAP: Duration = Duration::from_millis(100);

/// The burst case's quiet: past its debounce plus a walk of its tiny tree.
const BURST_QUIET: Duration = Duration::from_millis(2500);

/// The rescan debounce of the churn case, in milliseconds.
const CHURN_DEBOUNCE_MS: u64 = 200;

/// The gap between two `FocusGained` edges of the churn case, well inside [`CHURN_DEBOUNCE_MS`],
/// so the churn never goes quiet for a window.
const CHURN_GAP: Duration = Duration::from_millis(50);

/// How long the churn runs before the churn case removes its listed file.
const REMOVE_AFTER: Duration = Duration::from_millis(300);

/// Slack past the debounce cap within which the removed file must leave the listing.
const GONE_SLACK: Duration = Duration::from_secs(3);

/// The files the change case writes before its first listing, in byte order.
const CHANGE_BEFORE: [&str; 6] = [
    "gone/deep/only.md",
    "keep/a.md",
    "keep/b.md",
    "mid/x.md",
    "mid/y.md",
    "top.md",
];

/// The files the change case deletes, leaving their directories on disk.
const CHANGE_GONE: [&str; 2] = ["gone/deep/only.md", "mid/x.md"];

/// The files the change case creates.
const CHANGE_NEW: [&str; 2] = ["late/new.md", "mid/z.md"];

/// The files listed after the change case's rescan.
const CHANGE_AFTER: [&str; 6] = [
    "keep/a.md",
    "keep/b.md",
    "late/new.md",
    "mid/y.md",
    "mid/z.md",
    "top.md",
];

/// Serializes every `{set or clear a variable; start; clear}` section of this binary.
/// Mirrors `file_search_bounds.rs`'s `BOUNDS_ENV_LOCK`.
static PUBLISH_ENV_LOCK: Mutex<()> = Mutex::new(());

// --- Helpers ---------------------------------------------------------------

/// Acquires [`PUBLISH_ENV_LOCK`], recovering from poisoning so a panic in one case does not
/// cascade into the others.
fn lock_env() -> MutexGuard<'static, ()> {
    PUBLISH_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Creates a fresh temp dir to serve as a core `cwd`, and returns its guard and its CANONICAL
/// path, so the traversal root and the `display` strings line up.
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

/// Writes [`TREE_FILE_COUNT`] files spread over two levels of directories.
fn write_nested_tree(cwd: &Path) {
    for i in 0..TREE_FILE_COUNT {
        let dir = cwd.join(format!("d{}", i % 16)).join(format!("e{}", i % 4));
        write_file(&dir.join(format!("f_{i:05}.md")), "x");
    }
}

/// Starts a `WolfCore` rooted at `cwd` with `WOLF_RESCAN_DEBOUNCE_MS` set to `debounce_ms`, or
/// unset for `None`, and waits for its initial flush.
fn start_core_for(cwd: &Path, debounce_ms: Option<u64>) -> WolfCore {
    let (wake, waiter) = common::wake_channel();
    let started = {
        let _env = lock_env();
        match debounce_ms {
            Some(ms) => std::env::set_var("WOLF_RESCAN_DEBOUNCE_MS", ms.to_string()),
            None => std::env::remove_var("WOLF_RESCAN_DEBOUNCE_MS"),
        }
        let started = WolfCore::start(
            common::config_in(
                cwd.to_path_buf(),
                common::DEFAULT_COLS,
                common::DEFAULT_ROWS,
            ),
            wake,
        );
        std::env::remove_var("WOLF_RESCAN_DEBOUNCE_MS");
        started
    };
    let core = started.expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&core, common::FLUSH_TIMEOUT);
    core
}

/// Starts a file search on `core` with the filesystem watcher off (`WOLF_FS_WATCH=0`) and
/// `WOLF_SEARCH_FLUSH_MS` set to `flush_ms`, or unset for `None`.
fn start_listing(core: &WolfCore, wake: WakeFn, flush_ms: Option<u64>) -> FileSearch {
    let _env = lock_env();
    std::env::set_var("WOLF_FS_WATCH", "0");
    match flush_ms {
        Some(ms) => std::env::set_var("WOLF_SEARCH_FLUSH_MS", ms.to_string()),
        None => std::env::remove_var("WOLF_SEARCH_FLUSH_MS"),
    }
    let search = core.start_file_search(wake);
    std::env::remove_var("WOLF_SEARCH_FLUSH_MS");
    std::env::remove_var("WOLF_FS_WATCH");
    search
}

/// Forces an unfocused→focused edge on the captive nvim UI, which fires `FocusGained`:
/// `init.lua`'s `WolfFsEvents` forwards it as a forced, pathless `wolf_fs_changed`. Nvim fires
/// `FocusGained` only on the edge, so `false` goes first. Mirrors
/// `file_search_rescan.rs::refocus_ui`.
fn refocus_ui(core: &WolfCore) {
    core.set_ui_focus(false);
    core.set_ui_focus(true);
}

/// Polls `search` until `pred` accepts its state, waking on `wakes`, and panics with `desc` and
/// the listing seen last once `bound` has passed. Returns the `version` and listing it accepted.
fn poll_listing(
    search: &FileSearch,
    wakes: &common::FlushWaiter,
    bound: Duration,
    desc: &str,
    pred: impl Fn(&HashSet<String>) -> bool,
) -> (u64, HashSet<String>) {
    let deadline = Instant::now() + bound;
    loop {
        let (version, listed) = {
            let view = search.read();
            (view.version, displays(&view.entries))
        };
        if pred(&listed) {
            return (version, listed);
        }
        if Instant::now() >= deadline {
            panic!("timed out after {bound:?} waiting for {desc}; version {version}, {listed:?}");
        }
        let _ = wakes.wait_for_wake(common::POLL_INTERVAL);
    }
}

/// Polls `search` until it is `complete`, and returns its `version` and entry count read under
/// the guard that saw it complete.
fn wait_listing_complete(search: &FileSearch, wakes: &common::FlushWaiter) -> (u64, usize) {
    let deadline = Instant::now() + LISTING_TIMEOUT;
    loop {
        {
            let view = search.read();
            if view.complete {
                return (view.version, view.entries.len());
            }
        }
        if Instant::now() >= deadline {
            panic!("the file search did not reach `complete` within {LISTING_TIMEOUT:?}");
        }
        let _ = wakes.wait_for_wake(common::POLL_INTERVAL);
    }
}

/// The set of `display` strings of `entries`.
fn displays(entries: &[FileEntry]) -> HashSet<String> {
    entries.iter().map(|e| e.display.clone()).collect()
}

/// `files` as a set of owned display strings.
fn displays_set(files: &[&str]) -> HashSet<String> {
    files.iter().map(|f| (*f).to_owned()).collect()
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

// --- Tests -----------------------------------------------------------------

/// (1) Every version a walk publishes carries the tree index of exactly the entries it
/// publishes, in byte order of their displays, from the first flush to `complete`, and so does a
/// rescan's swap. At `complete`, `rel_path_for` maps every listed path to its `display` and an
/// unlisted path to nothing.
///
/// The walk flushes every [`SHORT_FLUSH_MS`], so the case reads several versions mid-walk.
#[test]
fn published_tree_indexes_the_published_entries() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();
    write_nested_tree(&cwd);

    let core = start_core_for(&cwd, None);
    let (wake, wakes) = common::wake_channel();
    let search = start_listing(&core, wake, Some(SHORT_FLUSH_MS));

    let deadline = Instant::now() + LISTING_TIMEOUT;
    let mut checked: Vec<u64> = Vec::new();
    let (entries, tree) = loop {
        let (version, complete, entries, tree) = {
            let view = search.read();
            let entries = view.entries.clone();
            (view.version, view.complete, entries, Arc::clone(&view.tree))
        };
        if checked.last() != Some(&version) {
            let mismatch = common::index_mismatch(&tree, &entries);
            assert!(
                mismatch.is_none(),
                "version {version} (complete={complete}, {} entries) published a tree index \
                 other than the index of its entries: {}; versions checked before it: \
                 {checked:?}",
                entries.len(),
                mismatch.unwrap_or_default()
            );
            let unordered = order_break(&entries);
            assert!(
                unordered.is_none(),
                "version {version} (complete={complete}, {} entries) published entries whose \
                 displays do not strictly ascend in byte order: {}; versions checked before it: \
                 {checked:?}",
                entries.len(),
                unordered.unwrap_or_default()
            );
            checked.push(version);
        }
        if complete {
            break (entries, tree);
        }
        assert!(
            Instant::now() < deadline,
            "the walk did not reach `complete` within {LISTING_TIMEOUT:?}; versions checked: \
             {checked:?}"
        );
        let _ = wakes.wait_for_wake(WALK_POLL);
    };

    assert_eq!(
        entries.len(),
        TREE_FILE_COUNT,
        "premise: the walk lists every file of the tree"
    );
    for entry in &entries {
        assert_eq!(
            tree.rel_path_for(&entry.path),
            Some(entry.display.as_str()),
            "rel_path_for({}) must give the listed entry's display",
            entry.path.display()
        );
    }
    for unlisted in [cwd.join("never_written.md"), cwd.join("d0")] {
        assert_eq!(
            tree.rel_path_for(&unlisted),
            None,
            "rel_path_for({}) names no listed file (a missing file, then a directory), so it \
             must give None",
            unlisted.display()
        );
    }

    write_file(&cwd.join("late").join("new.md"), "n");
    refocus_ui(&core);
    poll_listing(
        &search,
        &wakes,
        LISTING_TIMEOUT,
        "late/new.md to be listed by a rescan after its create and a FocusGained edge",
        |listed| listed.contains("late/new.md"),
    );

    let (version, entries, tree) = {
        let view = search.read();
        (view.version, view.entries.clone(), Arc::clone(&view.tree))
    };
    let mismatch = common::index_mismatch(&tree, &entries);
    assert!(
        mismatch.is_none(),
        "after the rescan's swap, version {version} ({} entries) carries a tree index other \
         than the index of its entries: {}",
        entries.len(),
        mismatch.unwrap_or_default()
    );
    let unordered = order_break(&entries);
    assert!(
        unordered.is_none(),
        "after the rescan's swap, version {version} ({} entries) carries entries whose displays \
         do not strictly ascend in byte order: {}",
        entries.len(),
        unordered.unwrap_or_default()
    );
    let late = TreeNode::File {
        name: "new.md".to_string(),
        rel_path: "late/new.md".to_string(),
        abs_path: cwd.join("late").join("new.md"),
    };
    assert!(
        tree.children_of("late").contains(&late),
        "the published index must hold late/new.md under late/; it holds {:?}",
        tree.children_of("late")
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

/// (2) A walk that finishes inside one flush interval publishes once, at its end, however many
/// entries it found.
#[test]
fn long_flush_interval_publishes_the_walk_once() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();
    write_nested_tree(&cwd);

    let core = start_core_for(&cwd, None);
    let (wake, wakes) = common::wake_channel();
    let search = start_listing(&core, wake, Some(LONG_FLUSH_MS));
    let (version, count) = wait_listing_complete(&search, &wakes);

    assert_eq!(
        count, TREE_FILE_COUNT,
        "premise: the walk lists every file of the tree"
    );
    assert_eq!(
        version,
        SEEDED_VERSION + 1,
        "a walk of {count} entries under a {LONG_FLUSH_MS} ms flush must publish once; it \
         started at version {SEEDED_VERSION} and completed at {version}"
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

/// (3) A walk that outlasts its flush interval publishes before it ends, as well as at its end.
/// Premise: a walk of [`TREE_FILE_COUNT`] files outlasts [`SHORT_FLUSH_MS`], as
/// `file_search_bounds.rs`'s budget case relies on.
#[test]
fn short_flush_interval_publishes_before_the_walk_ends() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();
    write_nested_tree(&cwd);

    let core = start_core_for(&cwd, None);
    let (wake, wakes) = common::wake_channel();
    let search = start_listing(&core, wake, Some(SHORT_FLUSH_MS));
    let (version, count) = wait_listing_complete(&search, &wakes);

    assert_eq!(
        count, TREE_FILE_COUNT,
        "premise: the walk lists every file of the tree"
    );
    assert!(
        version > SEEDED_VERSION + 1,
        "a walk of {count} entries under a {SHORT_FLUSH_MS} ms flush must publish before its \
         end; it started at version {SEEDED_VERSION} and completed at {version}"
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

/// (4) A burst of creates, each followed by a `FocusGained` edge, that lasts longer than the
/// debounce window, with every gap inside it, is walked once, after it goes quiet.
#[test]
fn burst_inside_the_debounce_window_walks_once() {
    let _ = common::require_nvim_bin();
    let debounce = Duration::from_millis(BURST_DEBOUNCE_MS);
    let span = BURST_GAP * (BURST_FILES as u32 - 1);
    assert!(
        span > debounce && span + debounce < debounce * RESCAN_MAX_WAIT_WINDOWS,
        "premise: the burst ({span:?}) must outlast the {debounce:?} debounce, and its quiet \
         must fall before the cap of {RESCAN_MAX_WAIT_WINDOWS} windows"
    );
    let (_dir, cwd) = temp_cwd();
    write_file(&cwd.join("keep.md"), "k");

    let core = start_core_for(&cwd, Some(BURST_DEBOUNCE_MS));
    let (wake, wakes) = common::wake_channel();
    let search = start_listing(&core, wake, None);
    wait_listing_complete(&search, &wakes);
    std::thread::sleep(BURST_QUIET);
    let v0 = search.read().version;

    let names: Vec<String> = (0..BURST_FILES)
        .map(|i| format!("burst_{i:02}.md"))
        .collect();
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(BURST_GAP);
        }
        write_file(&cwd.join(name), "b");
        refocus_ui(&core);
    }
    poll_listing(
        &search,
        &wakes,
        LISTING_TIMEOUT,
        "every burst file to be listed after the burst's FocusGained edges",
        |listed| names.iter().all(|n| listed.contains(n)),
    );
    std::thread::sleep(BURST_QUIET);

    let version = search.read().version;
    assert_eq!(
        version,
        v0 + 1,
        "{BURST_FILES} creates {BURST_GAP:?} apart under a {debounce:?} debounce must swap the \
         listing once; version was {v0} before the burst and is {version} after it"
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

/// (5) Steady `FocusGained` edges, never quiet for a debounce window, do not hold back a pending
/// rescan: a listed file removed while they go on leaves the listing within the cap of
/// `RESCAN_MAX_WAIT_WINDOWS` windows, plus slack, while the edges still go on.
#[test]
fn steady_churn_still_rescans_within_the_max_wait() {
    let _ = common::require_nvim_bin();
    let debounce = Duration::from_millis(CHURN_DEBOUNCE_MS);
    let gone_within = debounce * RESCAN_MAX_WAIT_WINDOWS + GONE_SLACK;
    let (_dir, cwd) = temp_cwd();
    for name in ["churn.md", "doomed.md", "keeper.md"] {
        write_file(&cwd.join(name), "c\n");
    }

    let core = start_core_for(&cwd, Some(CHURN_DEBOUNCE_MS));
    let (wake, wakes) = common::wake_channel();
    let search = start_listing(&core, wake, None);
    wait_listing_complete(&search, &wakes);

    let churn_started = Instant::now();
    let mut removed: Option<Instant> = None;
    let listed = loop {
        refocus_ui(&core);
        if removed.is_none() && churn_started.elapsed() >= REMOVE_AFTER {
            fs::remove_file(cwd.join("doomed.md")).expect("failed to remove doomed.md");
            removed = Some(Instant::now());
        }
        let (version, listed) = {
            let view = search.read();
            (view.version, displays(&view.entries))
        };
        if let Some(at) = removed {
            if !listed.contains("doomed.md") {
                break listed;
            }
            assert!(
                at.elapsed() < gone_within,
                "timed out after {gone_within:?} waiting for doomed.md to leave the listing \
                 while a FocusGained edge fires every {CHURN_GAP:?} under a {debounce:?} \
                 debounce; version {version}, {listed:?}"
            );
        }
        std::thread::sleep(CHURN_GAP);
    };
    assert!(
        listed.contains("keeper.md") && listed.contains("churn.md"),
        "the files left on disk must stay listed; got {listed:?}"
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

/// (6) A rescan that deletes files and creates others publishes a version whose tree index is the
/// index of its entries, a directory whose last file went among them, and that shares the
/// children of a directory the rescan left untouched with the version before, rather than
/// copying them.
#[test]
fn a_rescan_that_removes_and_adds_files_applies_its_change_to_the_index() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();
    for display in CHANGE_BEFORE {
        write_file(&cwd.join(display), "c\n");
    }

    let core = start_core_for(&cwd, None);
    let (wake, wakes) = common::wake_channel();
    let search = start_listing(&core, wake, None);
    wait_listing_complete(&search, &wakes);

    let (entries, old) = {
        let view = search.read();
        (view.entries.clone(), Arc::clone(&view.tree))
    };
    assert_eq!(
        displays(&entries),
        displays_set(&CHANGE_BEFORE),
        "premise: the first listing (left) holds the files written (right)"
    );
    let mismatch = common::index_mismatch(&old, &entries);
    assert!(
        mismatch.is_none(),
        "premise: the first listing's tree index is the index of its entries: {}",
        mismatch.unwrap_or_default()
    );
    assert_eq!(
        old.children_of("keep").len(),
        2,
        "premise: keep/ has two children before the rescan, so the sharing check below compares \
         two allocations rather than two empty slices; it has {:?}",
        old.children_of("keep")
    );

    for display in CHANGE_GONE {
        fs::remove_file(cwd.join(display))
            .unwrap_or_else(|e| panic!("failed to delete {display}: {e}"));
    }
    for display in CHANGE_NEW {
        write_file(&cwd.join(display), "c\n");
    }
    refocus_ui(&core);
    let after = displays_set(&CHANGE_AFTER);
    poll_listing(
        &search,
        &wakes,
        LISTING_TIMEOUT,
        "the rescan after the deletes, the creates and a FocusGained edge to list the files left",
        |listed| *listed == after,
    );

    let (version, entries, tree) = {
        let view = search.read();
        (view.version, view.entries.clone(), Arc::clone(&view.tree))
    };
    let mismatch = common::index_mismatch(&tree, &entries);
    assert!(
        mismatch.is_none(),
        "after a rescan that removed {CHANGE_GONE:?} and added {CHANGE_NEW:?}, version {version} \
         ({} entries) carries a tree index other than the index of its entries: {}",
        entries.len(),
        mismatch.unwrap_or_default()
    );
    let (before_keep, after_keep) = (old.children_of("keep"), tree.children_of("keep"));
    assert!(
        std::ptr::eq(before_keep, after_keep),
        "the rescan left keep/ untouched, so version {version} must share keep/'s children with \
         the version before it; they are at {:p} after and {:p} before ({after_keep:?} against \
         {before_keep:?}). Another address is a copy, as an index built or cloned whole makes",
        after_keep.as_ptr(),
        before_keep.as_ptr()
    );

    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

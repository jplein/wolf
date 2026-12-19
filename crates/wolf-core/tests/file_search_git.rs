//! A file search in a git working tree lists by the git rule of `specs/project-files.md`: the
//! tracked files and the untracked files no ignore rule matches, below the session's root, through
//! submodules and untracked nested repositories, with no cap. It lists the project again when the
//! repository's state changes: a `git add`, a checkout, a `git rm --cached`, an edit of
//! `info/exclude`, and an edit of a `.gitignore` above the session's root. An excludes file that
//! exists but cannot be opened counts as absent, as git counts it.
//!
//! Each case builds its repository with the real `git`, through [`git_in`], before its core
//! starts, and asserts the set of displays a complete search lists, written out by hand. Each runs
//! in process and, as `<name>_through_server`, on a session client, whose search the server lists
//! and sends.
//!
//! ## Premises about the components
//!
//! - `git` reads no system or global configuration under `GIT_CONFIG_NOSYSTEM=1` and
//!   `GIT_CONFIG_GLOBAL=/dev/null`, so the developer's configuration reaches none of the test's
//!   `git` commands. The core's listing still reads the global excludes file, as the git rule
//!   does, so one that matches a fixture's file changes that case's set.
//! - `git submodule add` of a local path needs `-c protocol.file.allow=always`: git refuses the
//!   file transport by default since 2.38.1.
//! - `git add`, `git rm --cached` and an edit of `info/exclude` change files under `.git/` alone,
//!   and a checkout that differs only by an ignored file writes only that file outside `.git/`.
//!   The watcher forwards neither, so in G4 to G6 only a re-listing on the repository's state
//!   makes the change show. G6's `.gitignore` lies above the session's root, outside its watch.
//! - A new watch forwards a catch-up rescan, so the re-listing cases [`settle`] once the search is
//!   complete, before they change the repository; else a late catch-up would list the change.
//! - Opening a symbolic link to itself fails with `ELOOP` for every account, which G7 asserts.
//!   gix counts a pattern file as absent only on `NotFound`, `IsADirectory` or `NotADirectory`
//!   (`read_in_full_ignore_missing` and `io_err_is_dir` in gix-glob 0.30.0's
//!   `src/search/pattern.rs`), and gix-ignore 0.25.0's `src/search.rs` follows the link. gix
//!   0.91.0's `excludes_file` (`src/config/cache/access.rs`) takes `core.excludesFile` from the
//!   resolved configuration, a repository's local value included. So gix alone fails G7's
//!   listing, when `list_repository` in `crates/wolf-core/src/git_listing.rs` reaches gix's
//!   `Repository::dirwalk`, which reads the excludes (gix 0.91.0's `src/repository/dirwalk.rs`).
//!   By then the index's entries are listed, and the walk the listing falls to only adds to them,
//!   so only an untracked file the walk drops tells a failed listing from one that succeeded.
//!   G7's lies deeper than the walk's `SEARCH_MAX_DEPTH_DEFAULT` (`crates/wolf-core/src/files.rs`).
//!
//! | ID | Test |
//! | --- | --- |
//! | G1 | [`git_rule_lists_tracked_and_unignored_files`] |
//! | G1s | [`git_rule_lists_tracked_and_unignored_files_through_server`] |
//! | G2 | [`a_root_below_the_top_lists_only_its_part`] |
//! | G2s | [`a_root_below_the_top_lists_only_its_part_through_server`] |
//! | G3 | [`a_repository_past_the_walks_entry_cap_lists_every_file`] |
//! | G3s | [`a_repository_past_the_walks_entry_cap_lists_every_file_through_server`] |
//! | G4a | [`git_add_of_an_ignored_file_lists_it`] |
//! | G4as | [`git_add_of_an_ignored_file_lists_it_through_server`] |
//! | G4b | [`a_checkout_lists_the_other_branchs_files`] |
//! | G4bs | [`a_checkout_lists_the_other_branchs_files_through_server`] |
//! | G4c | [`git_rm_cached_of_an_ignored_file_unlists_it`] |
//! | G4cs | [`git_rm_cached_of_an_ignored_file_unlists_it_through_server`] |
//! | G5 | [`an_info_exclude_edit_relists`] |
//! | G5s | [`an_info_exclude_edit_relists_through_server`] |
//! | G6 | [`a_gitignore_above_the_root_relists`] |
//! | G6s | [`a_gitignore_above_the_root_relists_through_server`] |
//! | G7 | [`an_unreadable_excludes_file_counts_as_absent`] |
//! | G7s | [`an_unreadable_excludes_file_counts_as_absent_through_server`] |

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{start_core_at, start_served_at, FlushWaiter, POLL_INTERVAL};
use wolf_core::{CoreApi, FileSearch, WakeFn};

/// How long a search of a small repository gets to reach `complete`.
const LISTING_TIMEOUT: Duration = Duration::from_secs(10);

/// How long G3's search of [`LARGE_FILES`] files gets to reach `complete`.
const LARGE_LISTING_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a re-listing gets to show a change to the repository, as `file_search_rescan.rs`'s
/// `RESCAN_TIMEOUT` bounds a rescan: far past a poll of the repository's state and the debounce.
const RESCAN_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a re-listing case waits once its search is complete, before it changes the
/// repository: past the debounce of the catch-up rescan a new watch forwards.
const SETTLE: Duration = Duration::from_millis(1500);

/// How many files G3 puts under `pkg/`: more than the walk's `SEARCH_MAX_ENTRIES_DEFAULT`
/// (`crates/wolf-core/src/files.rs`), so a walk under its default caps cannot list them all.
const LARGE_FILES: usize = 50_400;

/// The files G3 adds beside [`LARGE_FILES`], under directories whose names begin with a period.
const DOTTED_FILES: [&str; 3] = [
    ".buildkite/pipeline/README.md",
    ".circleci/config.yml",
    ".config/mise/.gitignore",
];

/// Runs `git` with `args` in `dir`, with the developer's configuration shut out on the command and
/// a fixed author, and panics with its output when it fails.
fn git_in(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Wolf Test")
        .env("GIT_AUTHOR_EMAIL", "wolf-test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Wolf Test")
        .env("GIT_COMMITTER_EMAIL", "wolf-test@example.invalid")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "premise: could not run git {args:?} in {}: {e}",
                dir.display()
            )
        });
    assert!(
        out.status.success(),
        "premise: git {args:?} in {} exited with {}; stderr: {}",
        dir.display(),
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Makes a repository in `dir` on the branch `main`.
fn git_init(dir: &Path) {
    git_in(dir, &["init", "-q", "-b", "main"]);
}

/// Commits what the index holds in `dir`.
fn git_commit(dir: &Path) {
    git_in(dir, &["commit", "-q", "-m", "fixture"]);
}

/// A fresh temp dir and its canonical path, which the core and Neovim report.
fn canonical_tempdir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create a temp dir");
    let path = fs::canonicalize(dir.path()).expect("failed to canonicalize the temp dir");
    (dir, path)
}

/// Writes `text` to `path`, creating its parent directories.
fn write_text(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", parent.display()));
    }
    fs::write(path, text).unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
}

/// Appends `text` to `path`, creating it when it is missing.
fn append_text(path: &Path, text: &str) {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap_or_else(|e| panic!("failed to open {}: {e}", path.display()));
    file.write_all(text.as_bytes())
        .unwrap_or_else(|e| panic!("failed to append to {}: {e}", path.display()));
}

/// A wake that does nothing, for a search whose state a case reads by polling.
fn no_wake() -> WakeFn {
    Arc::new(|| {})
}

/// The displays `search` lists.
fn displays(search: &FileSearch) -> BTreeSet<String> {
    search
        .read()
        .entries
        .iter()
        .map(|e| e.display.clone())
        .collect()
}

/// A set of displays from `names`.
fn set_of(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// Waits up to `bound` for `search` to reach `complete`, then returns whether it is `truncated`
/// and how many entries it holds. Panics with the displays seen last on a timeout.
fn wait_complete(search: &FileSearch, bound: Duration) -> (bool, usize) {
    let deadline = Instant::now() + bound;
    loop {
        {
            let state = search.read();
            if state.complete {
                return (state.truncated, state.entries.len());
            }
        }
        assert!(
            Instant::now() < deadline,
            "the file search did not reach `complete` within {bound:?}; it lists {} entries",
            search.read().entries.len()
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Polls `search` until `done` accepts its displays, for up to [`RESCAN_TIMEOUT`]. Panics with
/// `desc` and the displays seen last on a timeout.
fn poll_listing(
    search: &FileSearch,
    desc: &str,
    done: impl Fn(&BTreeSet<String>) -> bool,
) -> BTreeSet<String> {
    let deadline = Instant::now() + RESCAN_TIMEOUT;
    loop {
        let seen = displays(search);
        if done(&seen) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {RESCAN_TIMEOUT:?} waiting for {desc}; the search lists {seen:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Asserts that `got` equals `want`, printing what is missing from `got` and what it holds beyond
/// `want`, each its first few, with `what` saying what a difference means.
fn assert_listed(got: &BTreeSet<String>, want: &BTreeSet<String>, what: &str) {
    let missing: Vec<&String> = want.difference(got).take(10).collect();
    let extra: Vec<&String> = got.difference(want).take(10).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{what}. The search lists {} displays against {} expected; missing (first 10): \
         {missing:?}; listed beyond the expected (first 10): {extra:?}",
        got.len(),
        want.len()
    );
}

/// Sleeps [`SETTLE`].
fn settle() {
    std::thread::sleep(SETTLE);
}

/// Starts a core with `start` at `root` and a file search on it, and waits for the search to
/// reach `complete`, asserting it is not `truncated`.
fn started<C: CoreApi>(
    start: fn(PathBuf) -> (C, FlushWaiter),
    root: &Path,
) -> (C, FlushWaiter, FileSearch) {
    let (core, waiter) = start(root.to_path_buf());
    let search = core.start_file_search(no_wake());
    let (truncated, _) = wait_complete(&search, LISTING_TIMEOUT);
    assert!(
        !truncated,
        "the complete search of a small repository is `truncated`: a listing in a git working \
         tree stopped at a cap"
    );
    (core, waiter, search)
}

/// Ends `search`, then `core`.
fn finish<C: CoreApi>(core: C, search: FileSearch) {
    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

// --- G1 --------------------------------------------------------------------------------------

/// G1's body: a repository holding every kind of path the git rule decides on, the dotted
/// directories of the report among them.
fn git_rule_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, root) = canonical_tempdir();
    let (_lib_dir, lib) = canonical_tempdir();

    git_init(&root);
    write_text(&root.join(".gitignore"), "*.log\nbuild/\n");
    write_text(&root.join("README.md"), "# readme\n");
    write_text(&root.join(".circleci/config.yml"), "version: 2\n");
    write_text(&root.join(".buildkite/pipeline/README.md"), "# pipeline\n");
    write_text(&root.join(".config/mise/.gitignore"), "*.tmp\n");
    write_text(&root.join("kept.log"), "tracked though ignored\n");
    write_text(&root.join(".wolf/state.json"), "{}\n");
    write_text(&root.join("gone.md"), "deleted from disk\n");
    symlink("README.md", root.join("link-to-file")).expect("failed to link link-to-file");
    symlink(".circleci", root.join("link-to-dir")).expect("failed to link link-to-dir");
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["add", "-f", "kept.log"]);

    git_init(&lib);
    write_text(&lib.join("lib.md"), "# lib\n");
    git_in(&lib, &["add", "-A"]);
    git_commit(&lib);
    let lib_path = lib.to_str().expect("the temp path is UTF-8");
    git_in(
        &root,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "--quiet",
            "add",
            lib_path,
            "vendor/lib",
        ],
    );
    git_commit(&root);

    fs::remove_file(root.join("gone.md")).expect("failed to delete gone.md");
    write_text(&root.join("notes/untracked.md"), "untracked\n");
    write_text(&root.join("debug.log"), "ignored\n");
    write_text(&root.join("build/out.txt"), "ignored\n");
    fs::create_dir(root.join("nested")).expect("failed to create nested/");
    git_init(&root.join("nested"));
    write_text(
        &root.join("nested/n.md"),
        "untracked in a nested repository\n",
    );

    let (core, _waiter, search) = started(start, &root);
    assert_listed(
        &displays(&search),
        &set_of(&[
            ".gitignore",
            ".gitmodules",
            "README.md",
            ".circleci/config.yml",
            ".buildkite/pipeline/README.md",
            ".config/mise/.gitignore",
            "kept.log",
            "link-to-file",
            "notes/untracked.md",
            "vendor/lib/lib.md",
            "nested/n.md",
        ]),
        "a search in a git working tree must list the tracked files, `kept.log` though `*.log` \
         matches it, and the untracked files no ignore rule matches, through the submodule and \
         the nested repository. It must not list `debug.log` or `build/out.txt`, which are \
         ignored, `.wolf/state.json` though it is tracked, `gone.md`, which is missing from \
         disk, `link-to-dir`, a link to a directory, or anything under a `.git`",
    );
    finish(core, search);
}

/// G1. In a repository, a search lists the tracked files and the untracked files no ignore rule
/// matches, dotted directories included, and nothing else.
#[test]
fn git_rule_lists_tracked_and_unignored_files() {
    git_rule_case(start_core_at);
}

/// G1s. G1 through a session server.
#[test]
fn git_rule_lists_tracked_and_unignored_files_through_server() {
    git_rule_case(start_served_at);
}

// --- G2 --------------------------------------------------------------------------------------

/// G2's body: the session's root is `docs/`, below the top of the working tree.
fn below_top_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, repo) = canonical_tempdir();
    git_init(&repo);
    write_text(&repo.join(".gitignore"), "*.log\n");
    write_text(&repo.join("README.md"), "# readme\n");
    write_text(&repo.join("src/main.rs"), "fn main() {}\n");
    write_text(&repo.join("docs/a.md"), "# a\n");
    write_text(&repo.join("docs/skip.log"), "tracked though ignored\n");
    git_in(&repo, &["add", "-A"]);
    git_in(&repo, &["add", "-f", "docs/skip.log"]);
    git_commit(&repo);
    write_text(&repo.join("docs/.drafts/b.md"), "# b\n");
    write_text(&repo.join("docs/ignored.log"), "ignored\n");
    write_text(&repo.join("src/new.md"), "untracked outside the root\n");

    let (core, _waiter, search) = started(start, &repo.join("docs"));
    assert_listed(
        &displays(&search),
        &set_of(&["a.md", ".drafts/b.md", "skip.log"]),
        "a search rooted at docs/ must list the repository's files under docs/ alone, relative \
         to it: the tracked `skip.log` though the top's `*.log` matches it, and the untracked \
         `.drafts/b.md`. `ignored.log` listed means the top's ignore rule was not applied; a \
         file of `src/` or the top listed means the listing was not restricted to the root",
    );
    finish(core, search);
}

/// G2. A root below the top of the working tree lists the repository's files under it alone.
#[test]
fn a_root_below_the_top_lists_only_its_part() {
    below_top_case(start_core_at);
}

/// G2s. G2 through a session server.
#[test]
fn a_root_below_the_top_lists_only_its_part_through_server() {
    below_top_case(start_served_at);
}

// --- G3 --------------------------------------------------------------------------------------

/// G3's body. It writes its fixture's and its listing's times to stderr, which `--nocapture` or
/// Bazel's `--test_output=all` shows on a pass, to size [`LARGE_LISTING_TIMEOUT`] by.
fn large_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, root) = canonical_tempdir();
    let made = Instant::now();
    git_init(&root);
    for i in 0..LARGE_FILES {
        let dir = root.join(format!("pkg/p{}/d{}", i / 1000, (i / 100) % 10));
        if i % 100 == 0 {
            fs::create_dir_all(&dir)
                .unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
        }
        let path = dir.join(format!("f{}.md", i % 100));
        fs::write(&path, "x\n")
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
    }
    for name in DOTTED_FILES {
        write_text(&root.join(name), "dotted\n");
    }
    git_in(&root, &["add", "-A"]);
    let fixture = made.elapsed();

    let (core, _waiter) = start(root.clone());
    let listed = Instant::now();
    let search = core.start_file_search(no_wake());
    let (truncated, count) = wait_complete(&search, LARGE_LISTING_TIMEOUT);
    let listing = listed.elapsed();
    let _ = writeln!(
        std::io::stderr(),
        "G3: fixture of {} files made in {fixture:?}; listed complete in {listing:?}",
        LARGE_FILES + DOTTED_FILES.len()
    );

    assert!(
        !truncated,
        "the complete search of a repository of {} files is `truncated`: the listing stopped at \
         a cap, as the walk's entry cap or time budget stops it",
        LARGE_FILES + DOTTED_FILES.len()
    );
    assert_eq!(
        count,
        LARGE_FILES + DOTTED_FILES.len(),
        "the search lists {count} entries of a repository whose index holds {} files: fewer is \
         a listing that dropped files, more one that listed a file twice",
        LARGE_FILES + DOTTED_FILES.len()
    );
    let listed_names = displays(&search);
    let absent: Vec<&str> = DOTTED_FILES
        .into_iter()
        .filter(|name| !listed_names.contains(*name))
        .collect();
    assert!(
        absent.is_empty(),
        "the search of {count} entries does not list {absent:?}, files under directories whose \
         names begin with a period"
    );
    finish(core, search);
}

/// G3. A repository of more files than the walk's entry cap is listed whole, its dotted
/// directories included, with no `WOLF_SEARCH_*` override.
#[test]
fn a_repository_past_the_walks_entry_cap_lists_every_file() {
    large_case(start_core_at);
}

/// G3s. G3 through a session server.
#[test]
fn a_repository_past_the_walks_entry_cap_lists_every_file_through_server() {
    large_case(start_served_at);
}

// --- G4 to G6 --------------------------------------------------------------------------------

/// G4a's body: `new.log` sits on disk, ignored by the committed `*.log`, until `git add -f`.
fn git_add_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, root) = canonical_tempdir();
    git_init(&root);
    write_text(&root.join(".gitignore"), "*.log\n");
    write_text(&root.join("a.md"), "# a\n");
    git_in(&root, &["add", "-A"]);
    git_commit(&root);
    write_text(&root.join("new.log"), "ignored until added\n");

    let (core, _waiter, search) = started(start, &root);
    settle();
    let before = displays(&search);
    assert!(
        before.contains("a.md") && !before.contains("new.log"),
        "premise: the complete search must list a.md and not new.log, which `*.log` ignores \
         and the index lacks; it lists {before:?}"
    );

    git_in(&root, &["add", "-f", "new.log"]);
    poll_listing(
        &search,
        "new.log to be listed once `git add -f` tracked it",
        |seen| seen.contains("new.log"),
    );
    finish(core, search);
}

/// G4a. `git add -f` of an ignored file lists it.
#[test]
fn git_add_of_an_ignored_file_lists_it() {
    git_add_case(start_core_at);
}

/// G4as. G4a through a session server.
#[test]
fn git_add_of_an_ignored_file_lists_it_through_server() {
    git_add_case(start_served_at);
}

/// G4b's body: the branch `other` differs from `main` by the tracked `other.log` alone, which
/// `*.log` ignores, and the working tree is on `main` when the core starts.
fn checkout_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, root) = canonical_tempdir();
    git_init(&root);
    write_text(&root.join(".gitignore"), "*.log\n");
    write_text(&root.join("a.md"), "# a\n");
    git_in(&root, &["add", "-A"]);
    git_commit(&root);
    git_in(&root, &["checkout", "-q", "-b", "other"]);
    write_text(&root.join("other.log"), "tracked on other\n");
    git_in(&root, &["add", "-f", "other.log"]);
    git_commit(&root);
    git_in(&root, &["checkout", "-q", "main"]);
    assert!(
        !root.join("other.log").exists(),
        "premise: the checkout of main must remove other.log from the working tree"
    );

    let (core, _waiter, search) = started(start, &root);
    settle();
    let before = displays(&search);
    assert!(
        before.contains("a.md") && !before.contains("other.log"),
        "premise: the complete search on main must list a.md and not other.log, which only \
         `other` holds; it lists {before:?}"
    );

    git_in(&root, &["checkout", "-q", "other"]);
    poll_listing(
        &search,
        "other.log to be listed once the checkout of `other` tracked it",
        |seen| seen.contains("other.log"),
    );
    finish(core, search);
}

/// G4b. A checkout of another branch lists that branch's files.
#[test]
fn a_checkout_lists_the_other_branchs_files() {
    checkout_case(start_core_at);
}

/// G4bs. G4b through a session server.
#[test]
fn a_checkout_lists_the_other_branchs_files_through_server() {
    checkout_case(start_served_at);
}

/// G4c's body: `kept.log` is tracked though `*.log` matches it, until `git rm --cached`.
fn git_rm_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, root) = canonical_tempdir();
    git_init(&root);
    write_text(&root.join(".gitignore"), "*.log\n");
    write_text(&root.join("a.md"), "# a\n");
    write_text(&root.join("kept.log"), "tracked though ignored\n");
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["add", "-f", "kept.log"]);
    git_commit(&root);

    let (core, _waiter, search) = started(start, &root);
    settle();
    let before = displays(&search);
    assert!(
        before.contains("a.md") && before.contains("kept.log"),
        "premise: the complete search must list a.md and kept.log, which is tracked though \
         `*.log` matches it; it lists {before:?}"
    );

    git_in(&root, &["rm", "-q", "--cached", "kept.log"]);
    poll_listing(
        &search,
        "kept.log, still on disk, to be unlisted once `git rm --cached` untracked it",
        |seen| !seen.contains("kept.log") && seen.contains("a.md"),
    );
    finish(core, search);
}

/// G4c. `git rm --cached` of a file an ignore rule matches unlists it.
#[test]
fn git_rm_cached_of_an_ignored_file_unlists_it() {
    git_rm_case(start_core_at);
}

/// G4cs. G4c through a session server.
#[test]
fn git_rm_cached_of_an_ignored_file_unlists_it_through_server() {
    git_rm_case(start_served_at);
}

/// G5's body: the untracked `excluded.md` is listed until `.git/info/exclude` names it.
fn info_exclude_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, root) = canonical_tempdir();
    git_init(&root);
    write_text(&root.join("a.md"), "# a\n");
    git_in(&root, &["add", "-A"]);
    git_commit(&root);
    write_text(&root.join("excluded.md"), "untracked\n");

    let (core, _waiter, search) = started(start, &root);
    settle();
    let before = displays(&search);
    assert!(
        before.contains("a.md") && before.contains("excluded.md"),
        "premise: the complete search must list a.md and the untracked excluded.md; it lists \
         {before:?}"
    );

    append_text(&root.join(".git/info/exclude"), "\nexcluded.md\n");
    poll_listing(
        &search,
        "excluded.md to be unlisted once .git/info/exclude named it",
        |seen| !seen.contains("excluded.md") && seen.contains("a.md"),
    );
    finish(core, search);
}

/// G5. An edit of `.git/info/exclude` lists the project again.
#[test]
fn an_info_exclude_edit_relists() {
    info_exclude_case(start_core_at);
}

/// G5s. G5 through a session server.
#[test]
fn an_info_exclude_edit_relists_through_server() {
    info_exclude_case(start_served_at);
}

/// G6's body: the root is `docs/`, and the untracked `docs/secret.md` is listed until the
/// `.gitignore` at the top of the working tree names it.
fn gitignore_above_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, repo) = canonical_tempdir();
    git_init(&repo);
    write_text(&repo.join(".gitignore"), "*.log\n");
    write_text(&repo.join("docs/a.md"), "# a\n");
    git_in(&repo, &["add", "-A"]);
    git_commit(&repo);
    write_text(&repo.join("docs/secret.md"), "untracked\n");

    let (core, _waiter, search) = started(start, &repo.join("docs"));
    settle();
    let before = displays(&search);
    assert!(
        before.contains("a.md") && before.contains("secret.md"),
        "premise: the complete search of docs/ must list a.md and the untracked secret.md; it \
         lists {before:?}"
    );

    append_text(&repo.join(".gitignore"), "secret.md\n");
    poll_listing(
        &search,
        "secret.md to be unlisted once the .gitignore above the root named it",
        |seen| !seen.contains("secret.md") && seen.contains("a.md"),
    );
    finish(core, search);
}

/// G6. An edit of a `.gitignore` above the session's root lists the project again.
#[test]
fn a_gitignore_above_the_root_relists() {
    gitignore_above_case(start_core_at);
}

/// G6s. G6 through a session server.
#[test]
fn a_gitignore_above_the_root_relists_through_server() {
    gitignore_above_case(start_served_at);
}

// --- G7 --------------------------------------------------------------------------------------

/// G7's body: the repository's `core.excludesFile` names a symbolic link to itself, which exists
/// and which no account can open, the tracked `kept.log` matches the committed `*.log`, and the
/// untracked `deep.md` lies past the walk's depth cap, so that only the git rule lists it.
fn unreadable_excludes_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let (_dir, root) = canonical_tempdir();
    let (_loop_dir, loop_dir) = canonical_tempdir();
    let excludes = loop_dir.join("loop");
    symlink("loop", &excludes).expect("failed to link loop");
    let err = fs::File::open(&excludes).expect_err("premise: a link to itself must not open");
    assert!(
        !matches!(
            err.kind(),
            ErrorKind::NotFound | ErrorKind::IsADirectory | ErrorKind::NotADirectory
        ),
        "premise: opening a link to itself failed with {:?} ({err}), a kind gix counts as an \
         absent excludes file, so this fixture cannot tell an unreadable file from a missing one",
        err.kind()
    );

    git_init(&root);
    write_text(&root.join(".gitignore"), "*.log\n");
    write_text(&root.join("a.md"), "# a\n");
    write_text(&root.join("kept.log"), "tracked though ignored\n");
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["add", "-f", "kept.log"]);
    git_commit(&root);
    let deep = format!("{}deep.md", "d/".repeat(70));
    write_text(&root.join(&deep), "# deep\n");
    let excludes_path = excludes.to_str().expect("the temp path is UTF-8");
    git_in(&root, &["config", "core.excludesFile", excludes_path]);

    let (core, _waiter, search) = started(start, &root);
    assert_listed(
        &displays(&search),
        &set_of(&[".gitignore", "a.md", "kept.log", deep.as_str()]),
        "a search in a repository whose `core.excludesFile` cannot be opened must list as if it \
         were absent: the tracked files, `kept.log` though `*.log` matches it, and the untracked \
         deep file. `kept.log` missing means the listing did not run by the git rule; the deep \
         file missing alone, that the git listing failed and fell to the walk, whose depth cap \
         drops it",
    );
    finish(core, search);
}

/// G7. An excludes file that exists but cannot be opened counts as absent, as git counts it.
#[test]
fn an_unreadable_excludes_file_counts_as_absent() {
    unreadable_excludes_case(start_core_at);
}

/// G7s. G7 through a session server.
#[test]
fn an_unreadable_excludes_file_counts_as_absent_through_server() {
    unreadable_excludes_case(start_served_at);
}

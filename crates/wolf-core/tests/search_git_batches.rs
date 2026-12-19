//! A content search in a git working tree keeps its match cap and its errors across every run of
//! `rg` it makes: the cap counts the matches of the whole search, and a file `rg` cannot read
//! leaves the other files searched.
//!
//! Every case sets `WOLF_RG_BATCH_BYTES` to `1` before its core starts, a budget no path fits, so
//! each run of `rg` searches one listed file. The variable is process-global, so this file owns
//! its binary, and every case sets the same value through [`one_file_per_run`].
//!
//! Each case builds its repository with the real `git`, through [`git_in`], before its core
//! starts, and runs in process and, as `<name>_through_server`, on a session client. Every search
//! is a literal, case-insensitive, Markdown-only search for `needle`.
//!
//! ## Premises about the components
//!
//! - `git` reads no system or global configuration under `GIT_CONFIG_NOSYSTEM=1` and
//!   `GIT_CONFIG_GLOBAL=/dev/null`, so the developer's configuration reaches none of the test's
//!   `git` commands.
//! - The project's list hands over the index's entries in path order before the untracked files,
//!   so B3's `a.md` is the first file searched and the other files follow it.
//! - The pinned `rg` 15.2.0, given a path it cannot read, prints `rg: <path>: … (os error 13)` on
//!   stderr, searches the other paths it was given, prints its `summary` and exits with code 2,
//!   which core reports as `rg exited with code 2` (`crates/wolf-core/src/search.rs`). Measured
//!   on the macOS and Linux workers.
//! - A mode-`000` file is unreadable to any account but root; B3 panics as a premise failure
//!   when reading its `a.md` does not fail with `PermissionDenied`.
//!
//! A case resolves `rg` through `common::rg_bin_or_skip` and panics when none resolves, rather
//! than skipping.
//!
//! | ID | Test |
//! | --- | --- |
//! | B1 | [`the_match_cap_spans_the_batches`] |
//! | B1s | [`the_match_cap_spans_the_batches_through_server`] |
//! | B2 | [`a_search_of_exactly_the_cap_across_batches_is_not_truncated`] |
//! | B2s | [`a_search_of_exactly_the_cap_across_batches_is_not_truncated_through_server`] |
//! | B3 | [`a_file_rg_cannot_read_leaves_the_other_batches_searched`] |
//! | B3s | [`a_file_rg_cannot_read_leaves_the_other_batches_searched_through_server`] |

mod common;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use common::{start_core_at, start_served_at, FlushWaiter, POLL_INTERVAL};
use wolf_core::{CoreApi, SearchMatch, SearchOptions, WakeFn, SEARCH_MAX_MATCHES};

/// How long a content search of a small repository gets to reach `complete`.
const CONTENT_TIMEOUT: Duration = Duration::from_secs(30);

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

/// Writes `text` to `path`.
fn write_text(path: &Path, text: &str) {
    fs::write(path, text).unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
}

/// `count` lines `needle <i>`, each a match of a `needle` search.
fn needle_lines(count: usize) -> String {
    (0..count).fold(String::new(), |mut lines, i| {
        writeln!(lines, "needle {i}").expect("writing to a String cannot fail");
        lines
    })
}

/// A set of `rel_path`s from `names`.
fn set_of(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// Sets `WOLF_RG_BATCH_BYTES` to `1` once for the binary, before any case's core starts, and
/// resolves the pinned `rg`, panicking when none resolves.
fn one_file_per_run() {
    static SET: Once = Once::new();
    SET.call_once(|| std::env::set_var("WOLF_RG_BATCH_BYTES", "1"));
    common::rg_bin_or_skip().expect(
        "premise: no pinned rg resolves through WOLF_RG_BIN, which a content search case needs",
    );
}

/// What a complete content search published.
struct Searched {
    matches: Vec<SearchMatch>,
    truncated: bool,
    error: Option<String>,
}

impl Searched {
    /// The `rel_path` of every file the search matched.
    fn rel_paths(&self) -> BTreeSet<String> {
        self.matches.iter().map(|m| m.rel_path.clone()).collect()
    }
}

/// Runs a literal, case-insensitive, Markdown-only search for `needle` on `core` and waits up to
/// [`CONTENT_TIMEOUT`] for it to reach `complete`. Panics with the count of matches seen last on
/// a timeout.
fn needle_search<C: CoreApi>(core: &C) -> Searched {
    let opts = SearchOptions {
        query: "needle".to_owned(),
        use_regex: false,
        case_sensitive: false,
        all_files: false,
    };
    let wake: WakeFn = Arc::new(|| {});
    let session = core.start_search(opts, wake);
    let deadline = Instant::now() + CONTENT_TIMEOUT;
    loop {
        {
            let state = session.read();
            if state.complete {
                return Searched {
                    matches: state.matches.clone(),
                    truncated: state.truncated,
                    error: state.error.clone(),
                };
            }
        }
        assert!(
            Instant::now() < deadline,
            "the content search did not reach `complete` within {CONTENT_TIMEOUT:?}; it holds {} \
             matches",
            session.read().matches.len()
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Builds a repository of the committed Markdown files `names`, each holding
/// `SEARCH_MAX_MATCHES / 2` matching lines, starts a core in it with `start`, and searches it.
fn cap_search<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter), names: &[&str]) -> Searched {
    one_file_per_run();
    let (_dir, root) = canonical_tempdir();
    git_init(&root);
    let body = needle_lines(SEARCH_MAX_MATCHES / 2);
    for name in names {
        write_text(&root.join(name), &body);
    }
    git_in(&root, &["add", "-A"]);
    git_commit(&root);

    let (core, _waiter) = start(root);
    let found = needle_search(&core);
    core.shutdown().expect("shutdown should be Ok");
    found
}

// --- B1 --------------------------------------------------------------------------------------

/// B1's body: three files of half the cap each, so that no one run of `rg` reaches the cap.
fn cap_spans_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let found = cap_search(start, &["a.md", "b.md", "c.md"]);
    assert!(
        found.truncated && found.matches.len() == SEARCH_MAX_MATCHES,
        "three files of {} matching lines each hold {} matches, past the cap of \
         {SEARCH_MAX_MATCHES}: the search must keep exactly the cap and be `truncated`. It kept \
         {} matches and `truncated` is {}",
        SEARCH_MAX_MATCHES / 2,
        3 * (SEARCH_MAX_MATCHES / 2),
        found.matches.len(),
        found.truncated
    );
    assert_eq!(
        found.error, None,
        "stopping the search at the cap is not an error"
    );
}

/// B1. The match cap counts the matches of every run of `rg` in a search, not of one.
#[test]
fn the_match_cap_spans_the_batches() {
    cap_spans_case(start_core_at);
}

/// B1s. B1 through a session server.
#[test]
fn the_match_cap_spans_the_batches_through_server() {
    cap_spans_case(start_served_at);
}

// --- B2 --------------------------------------------------------------------------------------

/// B2's body: two files of half the cap each, exactly the cap across two runs of `rg`.
fn exact_cap_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let found = cap_search(start, &["a.md", "b.md"]);
    assert!(
        !found.truncated && found.matches.len() == SEARCH_MAX_MATCHES,
        "two files of {} matching lines each hold exactly the cap of {SEARCH_MAX_MATCHES}: the \
         search must keep every one and not be `truncated`. It kept {} matches and `truncated` \
         is {}",
        SEARCH_MAX_MATCHES / 2,
        found.matches.len(),
        found.truncated
    );
    assert_eq!(found.error, None, "the search ran to its end without error");
}

/// B2. A search whose runs of `rg` find exactly the cap between them keeps every match and is not
/// truncated.
#[test]
fn a_search_of_exactly_the_cap_across_batches_is_not_truncated() {
    exact_cap_case(start_core_at);
}

/// B2s. B2 through a session server.
#[test]
fn a_search_of_exactly_the_cap_across_batches_is_not_truncated_through_server() {
    exact_cap_case(start_served_at);
}

// --- B3 --------------------------------------------------------------------------------------

/// B3's body: the committed `a.md`, `b.md` and `c.md` and the untracked `d.md` each hold
/// `needle`, and `a.md`, the first file searched, is mode `000`.
///
/// Reading a failure: `error` set and the set empty is a search that stopped at `a.md`'s error;
/// the set right and `error` unset is the unreadable file's error dropped.
fn unreadable_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    one_file_per_run();
    let (_dir, root) = canonical_tempdir();
    git_init(&root);
    for name in ["a.md", "b.md", "c.md"] {
        write_text(&root.join(name), "needle\n");
    }
    git_in(&root, &["add", "-A"]);
    git_commit(&root);
    write_text(&root.join("d.md"), "needle, untracked\n");
    let unreadable = root.join("a.md");
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000))
        .expect("failed to make a.md mode 000");
    match fs::read(&unreadable) {
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {}
        other => panic!(
            "premise: reading the mode-000 a.md must fail with PermissionDenied, as for any \
             account but root; it gave {other:?}"
        ),
    }

    let (core, _waiter) = start(root);
    let found = needle_search(&core);
    core.shutdown().expect("shutdown should be Ok");

    let matched = found.rel_paths();
    let want = set_of(&["b.md", "c.md", "d.md"]);
    assert!(
        matched == want,
        "a search whose first file `rg` cannot read must still search the others: it matched \
         {matched:?} against {want:?} expected, with the error {:?}",
        found.error
    );
    assert_eq!(
        found.error.as_deref(),
        Some("rg exited with code 2"),
        "the unreadable a.md must leave the search's error for `rg`'s exit code 2; it matched \
         {matched:?}"
    );
}

/// B3. A file `rg` cannot read sets the search's error and leaves the other files searched.
#[test]
fn a_file_rg_cannot_read_leaves_the_other_batches_searched() {
    unreadable_case(start_core_at);
}

/// B3s. B3 through a session server.
#[test]
fn a_file_rg_cannot_read_leaves_the_other_batches_searched_through_server() {
    unreadable_case(start_served_at);
}

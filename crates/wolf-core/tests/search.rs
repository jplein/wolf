//! Integration tests for the ripgrep-backed content search
//! (`wolf_core::WolfCore::start_search` / `SearchSession` / `SearchMatch`) and the
//! open-at-line-and-column round-trip (`WolfCore::open_at`).
//!
//! These drive a REAL, hermetic Neovim (located via `WOLF_NVIM_BIN`, spawned by
//! `WolfCore::start`) AND a REAL, pinned `rg` subprocess (located via
//! `WOLF_RG_BIN`) — NO mocks, consistent with the project's real-tool policy and
//! the sibling `tests/file_search.rs`. The temp trees are seeded with `tempfile`.
//!
//! Surface exercised:
//! - `WolfCore::start_search(SearchOptions { query, use_regex, case_sensitive,
//!   all_files }, wake) -> SearchSession` (streams rg matches into a versioned
//!   snapshot behind a lock, sets `complete = true` when rg finishes).
//! - `SearchSession::read() -> SearchReadGuard` derefs to a view exposing
//!   `matches: Vec<SearchMatch>`, `complete: bool`, `version: u64`.
//! - `wolf_core::project(&matches)` (the pure projection) for the SORT assertions,
//!   since `matches` accumulate in rg emission order and are sorted on read.
//! - `WolfCore::open_at(path, line, col)` -> the buffer is edited and the cursor
//!   lands at line/col (observed via `read_snapshot().current_file`).
//! - The `.git/` / `.wolf/` exclusion: in both glob modes rg skips those two
//!   directories while still searching other dot-directories (`.github/`).
//! - The ceiling on a search: `SearchState::truncated` set when rg finds a matching line past
//!   `wolf_core::SEARCH_MAX_MATCHES` and is stopped, and unset at exactly the cap; a file over
//!   `wolf_core::SEARCH_MAX_FILESIZE` bytes skipped; and a long matched line stored as a window of
//!   `wolf_core::SEARCH_LINE_CONTEXT` characters each side of its first match.
//! - A range rg reports past the stripped line, as for a regex taking a CRLF line's `\r`, is
//!   clamped to `line_text`. A range with no text in the stripped line, empty or in its line
//!   ending, never places the stored window, and ranges are cut to the window.
//! - `SearchSession::projection(budget)`: capped at `wolf_core::SEARCH_MAX_ROWS` line rows, and
//!   built once for a version, so every read at one budget shares one `Arc`.
//! - What a project contains: outside a repository, the content search and the file-search walk
//!   (`WolfCore::start_file_search`) agree on which files `.gitignore`, `.ignore` and `.rgignore`
//!   hide, and the Markdown-only search covers every extension the pinned Neovim's filetype
//!   detection names `markdown`, in any case.
//!
//! ## rg-availability guard
//!
//! `nvim` is required (the whole wolf-core real-nvim suite panics without it via
//! `common::require_nvim_bin`). `rg` is guarded SEPARATELY by the shared
//! `common::rg_bin_or_skip`, which prints a loud SKIP banner: on a host with no
//! pinned rg staged the test is a no-op pass rather than a failure. The Bazel
//! `rust_test` injects `WOLF_RG_BIN` as `$(rootpath //bazel/rg:rg_tree)/rg/rg`
//! (a RUNFILES-RELATIVE path); `common::rg_bin_or_skip` resolves it to an ABSOLUTE
//! path and re-exports it so `start_search` spawns the right binary regardless of
//! the child's `current_dir`.

mod common;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wolf_core::{
    context_window, project, SearchMatch, SearchOptions, SearchSession, WakeFn, WolfCore,
    SEARCH_LINE_CONTEXT, SEARCH_MAX_FILESIZE, SEARCH_MAX_MATCHES, SEARCH_MAX_ROWS,
};

/// Upper bound for a single content search to reach `complete`. Generous: it
/// includes amortized nvim startup plus the rg subprocess spawn + JSON stream.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(10);

/// How long to block on a wake before re-checking `complete` (so we make progress
/// even if a wake is missed/coalesced).
const POLL_INTERVAL: Duration = Duration::from_millis(50);

// --- Helpers ---------------------------------------------------------------

/// Creates a fresh temp dir to serve as a core `cwd` and returns both the guard
/// (kept alive by the caller) and the CANONICAL path to it (temp dirs can sit
/// behind symlinks like macOS `/tmp -> /private/tmp`; canonicalizing keeps the
/// search root and the relativized `rel_path` strings consistent).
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

/// A `WakeFn` that signals on a channel, paired with the receiver the poll loop
/// waits on (mirrors `common::wake_channel`).
fn search_wake() -> (WakeFn, Receiver<()>) {
    let (tx, rx): (Sender<()>, Receiver<()>) = mpsc::channel();
    let wake: WakeFn = Arc::new(move || {
        let _ = tx.send(());
    });
    (wake, rx)
}

/// Starts a `WolfCore` rooted at `cwd` and waits for the initial attach/flush so
/// startup never races the test body.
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
    waiter.wait_for_initial_flush(&core, common::FLUSH_TIMEOUT);
    core
}

/// Runs a single search to completion and returns the collected `SearchMatch`es
/// (in rg emission order — callers sort via `project` where order matters).
fn run_search(core: &WolfCore, opts: SearchOptions) -> Vec<SearchMatch> {
    let (wake, wakes) = search_wake();
    let session: SearchSession = core.start_search(opts, wake);
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    loop {
        {
            let view = session.read();
            if view.complete {
                let out = view.matches.clone();
                drop(view);
                drop(session);
                return out;
            }
        }
        if Instant::now() >= deadline {
            panic!("content search did not reach `complete` within {SEARCH_TIMEOUT:?}");
        }
        let _ = wakes.recv_timeout(POLL_INTERVAL);
    }
}

/// Runs a single search until it is `complete` and returns the session, still holding its
/// state, for a test that reads the session itself rather than a copy of its matches.
fn run_search_keeping_session(core: &WolfCore, opts: SearchOptions) -> SearchSession {
    let (wake, wakes) = search_wake();
    let session: SearchSession = core.start_search(opts, wake);
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    while !session.read().complete {
        if Instant::now() >= deadline {
            panic!("content search did not reach `complete` within {SEARCH_TIMEOUT:?}");
        }
        let _ = wakes.recv_timeout(POLL_INTERVAL);
    }
    session
}

/// What a finished search published, read under one guard.
#[derive(Debug)]
struct SearchOutcome {
    matches: Vec<SearchMatch>,
    truncated: bool,
    error: Option<String>,
}

/// Runs a single search to completion and returns its matches, `truncated` flag and error.
fn run_search_outcome(core: &WolfCore, opts: SearchOptions) -> SearchOutcome {
    let (wake, wakes) = search_wake();
    let session: SearchSession = core.start_search(opts, wake);
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    loop {
        {
            let view = session.read();
            if view.complete {
                let out = SearchOutcome {
                    matches: view.matches.clone(),
                    truncated: view.truncated,
                    error: view.error.clone(),
                };
                drop(view);
                drop(session);
                return out;
            }
        }
        if Instant::now() >= deadline {
            panic!("content search did not reach `complete` within {SEARCH_TIMEOUT:?}");
        }
        let _ = wakes.recv_timeout(POLL_INTERVAL);
    }
}

/// A file of exactly `size` bytes whose first line is `needle` and whose rest is filler lines
/// that do not match it. No NUL byte, so rg never takes it for binary.
fn needle_file_of_size(size: usize) -> String {
    let filler = format!("{}\n", "x".repeat(63));
    let mut s = String::with_capacity(size + filler.len());
    s.push_str("needle\n");
    while s.len() < size {
        s.push_str(&filler);
    }
    s.truncate(size);
    s
}

/// `count` lines `needle <i>`, each a match of a `needle` search.
fn needle_lines(count: usize) -> String {
    (0..count).fold(String::new(), |mut lines, i| {
        writeln!(lines, "needle {i}").expect("writing to a String cannot fail");
        lines
    })
}

/// The set of `rel_path` strings across a slice of matches.
fn rel_paths(matches: &[SearchMatch]) -> BTreeSet<String> {
    matches.iter().map(|m| m.rel_path.clone()).collect()
}

/// The set of `line_number`s across a slice of matches.
fn line_numbers(matches: &[SearchMatch]) -> BTreeSet<u64> {
    matches.iter().map(|m| m.line_number).collect()
}

/// A `SearchOptions` with the given query and the remaining knobs supplied
/// positionally, to cut repetition at call sites.
fn opts(query: &str, use_regex: bool, case_sensitive: bool, all_files: bool) -> SearchOptions {
    SearchOptions {
        query: query.to_string(),
        use_regex,
        case_sensitive,
        all_files,
    }
}

// --- Tests -----------------------------------------------------------------

/// (1) Matches stream in and the session reaches `complete`; the projected file
/// groups are sorted case-insensitively by rel-path; lines within a file are
/// sorted by line number; and a known multi-submatch line yields the correct
/// `match_ranges` + `column`.
#[test]
fn search_streams_sorts_and_reports_ranges() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    // A line with the query twice, to exercise multi-submatch range collection.
    let zebra_line = "needle appears twice: needle";
    // apple.md (top-level, lowercase 'a'): matches on lines 1 and 3.
    write_file(
        &cwd.join("apple.md"),
        "the needle is here\nnothing to see\nanother needle line\n",
    );
    // Zebra.md (top-level, uppercase 'Z'): a single line with two submatches.
    write_file(
        &cwd.join("Zebra.md"),
        &format!("no match here\n{zebra_line}\n"),
    );
    // sub/mango.md (nested): a single match.
    write_file(
        &cwd.join("sub").join("mango.md"),
        "a needle in the subdir\n",
    );

    let core = start_core_in(&cwd);
    let matches = run_search(&core, opts("needle", false, false, false));

    assert!(!matches.is_empty(), "the search should surface matches");

    // Groups sort case-insensitively by rel-path: raw ASCII would put "Zebra.md" (0x5A) before
    // "apple.md" (0x61); the projection must order apple < sub/mango < Zebra.
    let groups = project(&matches);
    let order: Vec<&str> = groups.iter().map(|g| g.rel_path.as_str()).collect();
    assert_eq!(
        order,
        vec!["apple.md", "sub/mango.md", "Zebra.md"],
        "groups sorted case-insensitively by rel_path (got {order:?})"
    );

    // --- lines within apple.md sorted by line number -------------------------
    let apple = groups
        .iter()
        .find(|g| g.rel_path == "apple.md")
        .expect("apple.md group present");
    let apple_lines: Vec<u64> = apple
        .match_indices
        .iter()
        .map(|&i| matches[i].line_number)
        .collect();
    assert_eq!(
        apple_lines,
        vec![1, 3],
        "apple.md matches ordered by line number (got {apple_lines:?})"
    );

    // --- match_ranges + column for the double-match Zebra line ---------------
    let zebra = matches
        .iter()
        .find(|m| m.rel_path == "Zebra.md")
        .expect("Zebra.md match present");
    assert_eq!(zebra.line_number, 2, "the two-match line is line 2");
    assert_eq!(
        zebra.line_text, zebra_line,
        "line_text is the raw line, newline stripped"
    );

    // Byte offsets computed from the fixture rather than hand-counted.
    let first = zebra_line.find("needle").expect("first needle") as u32;
    let second = zebra_line.rfind("needle").expect("second needle") as u32;
    let needle_len = "needle".len() as u32;
    assert_eq!(
        zebra.match_ranges,
        vec![(first, first + needle_len), (second, second + needle_len)],
        "both submatches collected as byte [start,end) ranges"
    );
    assert_eq!(
        zebra.column, first,
        "column is the first submatch byte start (0-based)"
    );

    // Every match's abs_path is absolute and lives under the (canonical) root.
    for m in &matches {
        assert!(
            m.abs_path.is_absolute(),
            "abs_path should be absolute: {m:?}"
        );
        let canon = m
            .abs_path
            .canonicalize()
            .expect("each match abs_path should exist on disk");
        assert!(
            canon.starts_with(&cwd),
            "match abs_path {canon:?} should live under the root {cwd:?}"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// (2) `all_files=false` restricts rg to the Markdown extensions and EXCLUDES
/// a matching `.txt`; `all_files=true` removes the glob and INCLUDES it.
#[test]
fn all_files_toggles_the_txt_filter() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    write_file(&cwd.join("keep.md"), "needle in markdown\n");
    write_file(&cwd.join("keep.markdown"), "needle in markdown ext\n");
    write_file(&cwd.join("notes.txt"), "needle in plain text\n");

    let core = start_core_in(&cwd);

    // Default (Markdown only): the .txt must not appear, but both markdown exts do.
    let md_only = rel_paths(&run_search(&core, opts("needle", false, false, false)));
    assert!(
        md_only.contains("keep.md"),
        "Markdown-only search should include keep.md; got {md_only:?}"
    );
    assert!(
        md_only.contains("keep.markdown"),
        "Markdown-only search should include keep.markdown; got {md_only:?}"
    );
    assert!(
        !md_only.contains("notes.txt"),
        "Markdown-only search must EXCLUDE notes.txt; got {md_only:?}"
    );

    // all_files: the .txt is now included.
    let all = rel_paths(&run_search(&core, opts("needle", false, false, true)));
    assert!(
        all.contains("notes.txt"),
        "all-files search must INCLUDE notes.txt; got {all:?}"
    );
    assert!(
        all.contains("keep.md"),
        "all-files search still includes markdown; got {all:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (2b) `.git/` and `.wolf/` are never searched, in either glob mode, while another
/// dot-directory (`.github/`) still is. `.git/notes.md` and `.wolf/cache.md` are
/// Markdown, so the Markdown-only mode must exclude them despite its include globs;
/// `.git/hooks/pre-commit` is not, so only the all-files mode could reach it.
#[test]
fn git_and_wolf_dirs_are_excluded() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    // Nothing under `.git/info/`: rg treats the root as a repo and reads `info/exclude`.
    write_file(&cwd.join("keep.md"), "needle in a plain file\n");
    write_file(
        &cwd.join(".github").join("ci.md"),
        "needle in a hidden dir\n",
    );
    write_file(
        &cwd.join(".git").join("hooks").join("pre-commit"),
        "#!/bin/sh\n# needle in a git hook\n",
    );
    write_file(
        &cwd.join(".git").join("notes.md"),
        "needle in git metadata\n",
    );
    write_file(
        &cwd.join(".wolf").join("cache.md"),
        "needle in wolf state\n",
    );

    let core = start_core_in(&cwd);

    for all_files in [true, false] {
        let found = rel_paths(&run_search(&core, opts("needle", false, false, all_files)));
        assert!(
            found.contains("keep.md"),
            "all_files={all_files}: keep.md must hit; its absence means the search itself \
             failed, not that the exclusion works. Got {found:?}"
        );
        assert!(
            found.contains(".github/ci.md"),
            "all_files={all_files}: .github/ci.md must hit; its absence means the exclusion \
             is too broad (e.g. every dot-directory, or `--hidden` dropped). Got {found:?}"
        );
        let leaked: Vec<&String> = found
            .iter()
            .filter(|p| p.starts_with(".git/") || p.starts_with(".wolf/"))
            .collect();
        assert!(
            leaked.is_empty(),
            "all_files={all_files}: no hit may come from .git/ or .wolf/; these leaked, so rg \
             is not given the exclusion globs (or the Markdown include globs override them): \
             {leaked:?}. Got {found:?}"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// (3) `use_regex=false` treats the query as a LITERAL (a regex metachar matches
/// itself); `use_regex=true` honors a real regex.
#[test]
fn use_regex_literal_vs_regex() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    // Line 1 contains the literal "a.c"; line 2 contains "abc" (no literal dot).
    write_file(
        &cwd.join("regex.md"),
        "literal a.c here\nalphabet abc end\n",
    );

    let core = start_core_in(&cwd);

    // Literal: "a.c" matches ONLY the line containing the literal dot (line 1).
    let literal = line_numbers(&run_search(&core, opts("a.c", false, false, false)));
    assert_eq!(
        literal,
        BTreeSet::from([1]),
        "literal a.c matches only the literal-dot line; got {literal:?}"
    );

    // Regex: "a.c" ('.' = any char) matches BOTH "a.c" (line 1) and "abc" (line 2).
    let regex = line_numbers(&run_search(&core, opts("a.c", true, false, false)));
    assert_eq!(
        regex,
        BTreeSet::from([1, 2]),
        "regex a.c matches both a.c and abc; got {regex:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (4) `case_sensitive` flips matching on a mixed-case query: true matches only the
/// exact case, false matches both.
#[test]
fn case_sensitive_differs_on_mixed_case() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    // Line 1 has capitalized "Needle"; line 2 has lowercase "needle".
    write_file(
        &cwd.join("case.md"),
        "Needle upper case\nneedle lower case\n",
    );

    let core = start_core_in(&cwd);

    // Case-sensitive (lowercase query): only the lowercase line (line 2) matches.
    let sensitive = line_numbers(&run_search(&core, opts("needle", false, true, false)));
    assert_eq!(
        sensitive,
        BTreeSet::from([2]),
        "case-sensitive 'needle' matches only the lowercase line; got {sensitive:?}"
    );

    // Case-insensitive: both lines match.
    let insensitive = line_numbers(&run_search(&core, opts("needle", false, false, false)));
    assert_eq!(
        insensitive,
        BTreeSet::from([1, 2]),
        "case-insensitive 'needle' matches both lines; got {insensitive:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (5) `open_at` round-trip: opening a matched file at a line/col makes it the
/// current buffer (observed via `read_snapshot().current_file`), and the core
/// stays responsive afterward.
#[test]
fn open_at_round_trip() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    let target = cwd.join("open_me.md");
    write_file(
        &target,
        "first line\nsecond line has a needle\nthird line\n",
    );

    let core = start_core_in(&cwd);

    // Find the match so we open at a real line/col (rg line 1-based, col 0-based).
    let matches = run_search(&core, opts("needle", false, false, false));
    let m = matches
        .iter()
        .find(|m| m.rel_path == "open_me.md")
        .expect("open_me.md match present");
    let line = m.line_number;
    let col = u64::from(m.column);

    let canonical_opened = target
        .canonicalize()
        .expect("target file should exist on disk");

    core.open_at(target.clone(), line, col);

    // Poll current_file() until it equals the opened path (canonicalized, robust to
    // the macOS /var -> /private/var symlink).
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    let mut current: Option<PathBuf> = None;
    while Instant::now() < deadline {
        current = core.read_snapshot().current_file.clone();
        if let Some(ref path) = current {
            if let Ok(canon) = path.canonicalize() {
                if canon == canonical_opened {
                    break;
                }
            }
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    let current = current.expect("current_file should be set after open_at");
    let canonical_current = current.canonicalize().unwrap_or_else(|_| current.clone());
    assert_eq!(
        canonical_current, canonical_opened,
        "open_at should make the matched file the current buffer \
         (current={current:?}, opened={target:?})"
    );

    // Core stays responsive: the snapshot advanced past the initial attach flush.
    assert!(
        core.read_snapshot().seq >= 1,
        "core should stay responsive after open_at (snapshot seq >= 1)"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (6) A regex that takes the `\r` of a CRLF line gets ranges clamped to the stripped line.
///
/// Measured premise: pinned rg 15.2.0 reports `world.*` on `<100 x> hello world\r\n` as `start`
/// 107, `end` 113, because `.` takes the `\r`: one byte past the 112-byte stripped line.
#[test]
fn crlf_regex_range_stays_within_the_line() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    let line = format!("{} hello world", "x".repeat(100));
    write_file(&cwd.join("crlf.md"), &format!("{line}\r\n"));

    let core = start_core_in(&cwd);
    let matches = run_search(&core, opts("world.*", true, false, false));

    assert_eq!(
        matches.len(),
        1,
        "the one CRLF line matches once; none means the search failed: {matches:?}"
    );
    let m = &matches[0];
    assert_eq!(
        m.line_text, line,
        "a line shorter than the window is stored whole with its \\r\\n stripped"
    );
    for &(s, e) in &m.match_ranges {
        assert!(
            s <= e && e as usize <= m.line_text.len(),
            "every range must end within the {}-byte line_text; ({s}, {e}) runs past it, so rg's \
             range over the \\r was copied unclamped: {m:?}",
            m.line_text.len()
        );
    }
    let &(s, e) = m
        .match_ranges
        .first()
        .expect("the match keeps its non-empty range");
    assert_eq!(
        m.line_text.get(s as usize..e as usize),
        Some("world"),
        "the clamped range is `world`; `None` means it runs past the line or splits a char, other \
         text means it was clamped to the wrong place: {m:?}"
    );

    let cw = context_window(&m.line_text, &m.match_ranges, 40);
    assert!(
        !cw.truncated_right,
        "the match ends at the line end, so a window centred on it reaches the end: {cw:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (7) A matched line far longer than the sidebar shows is stored as a bounded window around
/// its match, which `context_window` treats exactly as it would the whole line.
#[test]
fn long_line_is_stored_as_a_bounded_window() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    let line = format!("{}needle{}", "a".repeat(20_000), "b".repeat(20_000));
    let at = line.find("needle").expect("fixture holds the needle");
    write_file(&cwd.join("long.md"), &format!("{line}\n"));

    let core = start_core_in(&cwd);
    let matches = run_search(&core, opts("needle", false, false, false));

    assert_eq!(
        matches.len(),
        1,
        "the one long line matches once; none means the search failed"
    );
    let m = &matches[0];
    let stored = m.line_text.chars().count();
    assert!(
        stored <= 3 * SEARCH_LINE_CONTEXT,
        "the stored line must be a window of at most {} characters, not the {}-character line: \
         got {stored}",
        3 * SEARCH_LINE_CONTEXT,
        line.chars().count()
    );
    assert_eq!(
        m.match_ranges.len(),
        1,
        "one submatch, one range: {:?}",
        m.match_ranges
    );
    let (s, e) = m.match_ranges[0];
    assert_eq!(
        m.line_text.get(s as usize..e as usize),
        Some("needle"),
        "the range indexes the stored window; `None` means it still holds the file line's \
         offset ({s}, {e}) rather than one re-based into the window"
    );
    assert_eq!(
        m.column, at as u32,
        "column stays the byte column in the file's line, which open_at needs; the window's \
         offset of the match means it was taken from the re-based range"
    );

    let whole = [(at as u32, (at + "needle".len()) as u32)];
    for budget in [40, SEARCH_LINE_CONTEXT - 1] {
        assert_eq!(
            context_window(&m.line_text, &m.match_ranges, budget),
            context_window(&line, &whole, budget),
            "at budget {budget}, the stored window must project as the whole line does; a \
             difference means the window keeps too little context on one side of the match"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// (8) A search finding more matching lines than `SEARCH_MAX_MATCHES` keeps exactly that many,
/// sets `truncated`, and records no error for the rg it stopped.
///
/// The matches are split over files because the cap counts lines across files, which rg's
/// per-file `--max-count` would not. Core stops rg at the `end` of the second file rg prints, and
/// pinned rg 15.2.0 prints each file's events together, over 300 KB of JSON a file, far more than
/// a pipe buffer, so rg is still writing the third when core stops it.
#[test]
fn search_stops_at_the_match_cap() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    let body = needle_lines(SEARCH_MAX_MATCHES);
    write_file(&cwd.join("a.md"), &body);
    write_file(&cwd.join("b.md"), &body);
    write_file(&cwd.join("c.md"), &body);

    let core = start_core_in(&cwd);
    let out = run_search_outcome(&core, opts("needle", false, false, false));

    assert_eq!(
        out.matches.len(),
        SEARCH_MAX_MATCHES,
        "the search keeps exactly the cap; {} means no cap, fewer means it stopped early",
        3 * SEARCH_MAX_MATCHES
    );
    assert!(
        out.truncated,
        "a search stopped at the cap must publish `truncated`, or a panel cannot tell it from \
         a complete one"
    );
    assert_eq!(
        out.error, None,
        "stopping rg at the cap is not an error; an error means the killed rg's exit was \
         classified as a failure"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (9) A search with exactly `SEARCH_MAX_MATCHES` matching lines keeps them all and is not
/// truncated: only a match past the cap stops rg.
#[test]
fn search_at_the_match_cap_is_not_truncated() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    write_file(&cwd.join("exact.md"), &needle_lines(SEARCH_MAX_MATCHES));

    let core = start_core_in(&cwd);
    let out = run_search_outcome(&core, opts("needle", false, false, false));

    assert_eq!(
        out.matches.len(),
        SEARCH_MAX_MATCHES,
        "every one of exactly the cap's matches is kept; fewer means the cap stops a match early"
    );
    assert!(
        !out.truncated,
        "a search that found exactly the cap was not cut short, so `truncated` must stay unset"
    );
    assert_eq!(out.error, None, "the search ran to its end without error");

    core.shutdown().expect("shutdown should be Ok");
}

/// (10) rg skips a file over `SEARCH_MAX_FILESIZE` bytes and searches one of exactly that size.
///
/// Measured premise: pinned rg 15.2.0's `--max-filesize N` keeps a file of N bytes and skips
/// one of N + 1.
#[test]
fn search_skips_files_over_the_size_limit() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    let limit = usize::try_from(SEARCH_MAX_FILESIZE).expect("the size limit fits a usize");
    write_file(&cwd.join("small.md"), "needle\n");
    write_file(&cwd.join("edge.md"), &needle_file_of_size(limit));
    write_file(&cwd.join("big.md"), &needle_file_of_size(limit + 1));
    for (name, size) in [
        ("edge.md", SEARCH_MAX_FILESIZE),
        ("big.md", SEARCH_MAX_FILESIZE + 1),
    ] {
        let len = fs::metadata(cwd.join(name)).expect("fixture written").len();
        assert_eq!(len, size, "fixture {name} must be exactly {size} bytes");
    }

    let core = start_core_in(&cwd);
    let found = rel_paths(&run_search(&core, opts("needle", false, false, false)));

    assert!(
        found.contains("small.md"),
        "small.md must hit; its absence means the search itself failed: {found:?}"
    );
    assert!(
        found.contains("edge.md"),
        "a file of exactly the limit is searched; its absence means rg got a smaller limit: \
         {found:?}"
    );
    assert!(
        !found.contains("big.md"),
        "a file one byte over the limit is skipped; its presence means rg got no size limit, \
         or a larger one: {found:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (11) An empty range, such as the leading one `^|needle` gives, never places the stored
/// window: the window centers on the first range with text in the line.
///
/// Measured premise: pinned rg 15.2.0 reports `^|needle` on `<2000 a>needle\n` as the
/// submatches `(0, 0)` and `(2000, 2006)`, on macOS and Linux alike.
#[test]
fn empty_leading_range_does_not_place_the_window() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    write_file(
        &cwd.join("caret.md"),
        &format!("{}needle\n", "a".repeat(2000)),
    );

    let core = start_core_in(&cwd);
    let matches = run_search(&core, opts("^|needle", true, false, false));

    assert_eq!(
        matches.len(),
        1,
        "the one line matches once; none means the search failed: {matches:?}"
    );
    let m = &matches[0];
    assert_eq!(
        m.match_ranges.len(),
        1,
        "the `needle` range is kept and the empty one dropped; no range means the empty `(0, 0)` \
         placed the window at the line's head and `needle` fell outside it, two means the empty \
         range was kept: {:?}",
        m.match_ranges
    );
    let (s, e) = m.match_ranges[0];
    assert_eq!(
        m.line_text.get(s as usize..e as usize),
        Some("needle"),
        "the kept range indexes `needle` in the stored window; other text or `None` means the \
         window or its re-based range is wrong: {m:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (12) A range rg puts wholly in the stripped line ending, such as a CRLF line's `\r`, is
/// clamped empty and dropped before it can place the stored window, so the window is the
/// line's head, as for a match with no range.
///
/// Measured premise: pinned rg 15.2.0 reports `\r` on `head<2000 a>tail\r\n` as the one
/// submatch `(2008, 2009)`, past the 2008-byte stripped line, on macOS and Linux alike.
#[test]
fn line_ending_range_does_not_place_the_window() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    write_file(
        &cwd.join("crlf_long.md"),
        &format!("head{}tail\r\n", "a".repeat(2000)),
    );

    let core = start_core_in(&cwd);
    let matches = run_search(&core, opts(r"\r", true, false, false));

    assert_eq!(
        matches.len(),
        1,
        "the one CRLF line matches once; none means the search failed: {matches:?}"
    );
    let m = &matches[0];
    assert!(
        m.match_ranges.is_empty(),
        "the `\\r` range has no text in the stripped line, so none is kept: {:?}",
        m.match_ranges
    );
    assert!(
        m.line_text.starts_with("head"),
        "the stored window is the line's head; a window ending in `tail` means the unclamped \
         `\\r` range placed it at the line's tail: {:?}…{:?}",
        m.line_text.get(..8),
        m.line_text.get(m.line_text.len().saturating_sub(8)..)
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (13) A match running past the stored window's right edge is cut at it, and a match wholly
/// past the window is dropped.
///
/// Measured premise: pinned rg 15.2.0 reports `needleb*` on
/// `<2000 a>needle<20000 b>needle\n` as the submatches `(2000, 22006)` and `(22006, 22012)`,
/// on macOS and Linux alike. The window is `3 * SEARCH_LINE_CONTEXT` characters from
/// `2000 - SEARCH_LINE_CONTEXT`.
#[test]
fn ranges_are_cut_to_the_stored_window() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    write_file(
        &cwd.join("far.md"),
        &format!("{}needle{}needle\n", "a".repeat(2000), "b".repeat(20_000)),
    );

    let core = start_core_in(&cwd);
    let matches = run_search(&core, opts("needleb*", true, false, false));

    assert_eq!(
        matches.len(),
        1,
        "the one line matches once; none means the search failed: {matches:?}"
    );
    let m = &matches[0];
    for &(s, e) in &m.match_ranges {
        assert!(
            s < e && e as usize <= m.line_text.len(),
            "every range is non-empty and ends within the {}-byte line_text; ({s}, {e}) running \
             past it means a range was not cut to the window, and a reversed one means a range \
             past the window was not dropped: {:?}",
            m.line_text.len(),
            m.match_ranges
        );
    }
    assert_eq!(
        m.match_ranges,
        vec![(SEARCH_LINE_CONTEXT as u32, (3 * SEARCH_LINE_CONTEXT) as u32)],
        "the first match is cut at the window's right edge and the second, past the window, is \
         dropped"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (14) A session's projection is capped at `SEARCH_MAX_ROWS` line rows and built once for a
/// version: every later read at one budget shares the first read's `Arc`.
///
/// Premise: after `complete` the streaming task writes nothing more, so the version is fixed
/// and every read below is of one version. The test asserts it rather than trusting it.
#[test]
fn session_projection_is_capped_and_shared_by_every_read() {
    const BUDGET: usize = 80;
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    let total = SEARCH_MAX_ROWS + 50;
    write_file(&cwd.join("many.md"), &needle_lines(total));

    let core = start_core_in(&cwd);
    let session = run_search_keeping_session(&core, opts("needle", false, false, false));
    let version = session.read().version;

    let first = session.projection(BUDGET);
    assert_eq!(
        first.total_matches, total,
        "the projection counts every match the session holds; another count means the search \
         itself found a different set"
    );
    assert_eq!(
        first.shown_matches, SEARCH_MAX_ROWS,
        "the session's projection must stop at SEARCH_MAX_ROWS of {total} matches; {total} means \
         the session projects uncapped, so a front-end's cost grows with every match"
    );
    assert_eq!(
        first.files.len(),
        1,
        "every match is in many.md, so one file row: {:?}",
        first.files.iter().map(|f| &f.rel_path).collect::<Vec<_>>()
    );
    assert_eq!(
        first.version, version,
        "the projection must be of the session's current version"
    );

    for read in 2..=6 {
        let again = session.projection(BUDGET);
        assert!(
            Arc::ptr_eq(&first, &again),
            "read {read} of version {version} at budget {BUDGET} must share the first read's \
             Arc; a fresh one means the session builds a projection on every read, which is the \
             per-update rebuild the cache exists to prevent"
        );
    }
    assert_eq!(
        session.read().version,
        version,
        "premise: a complete session's version no longer moves, so the reads above were of one \
         version"
    );

    drop(session);
    core.shutdown().expect("shutdown should be Ok");
}

/// Runs a file search (the picker's and the tree's walk) on `core` until it is `complete`, and
/// returns the `display` of every file it lists.
fn file_listing(core: &WolfCore) -> BTreeSet<String> {
    let (wake, wakes) = search_wake();
    let search = core.start_file_search(wake);
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    loop {
        {
            let view = search.read();
            if view.complete {
                return view.entries.iter().map(|e| e.display.clone()).collect();
            }
        }
        if Instant::now() >= deadline {
            panic!("file search did not reach `complete` within {SEARCH_TIMEOUT:?}");
        }
        let _ = wakes.recv_timeout(POLL_INTERVAL);
    }
}

/// (15) Outside a repository, the file-search walk and the content search agree on which files
/// the ignore files hide: `.gitignore` hides `ignored.md` from both, and `.ignore` and
/// `.rgignore` hide nothing from either.
///
/// Premise: no directory from the temp cwd up to `/` holds `.git`, so neither tool is inside a
/// repository; the case panics when one does.
#[test]
fn walk_and_search_agree_on_ignore_files_outside_a_repository() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();
    if let Some(repo) = cwd.ancestors().find(|a| a.join(".git").exists()) {
        panic!(
            "premise: the temp cwd {} must not be inside a repository, but {} holds `.git`",
            cwd.display(),
            repo.display()
        );
    }

    write_file(&cwd.join(".gitignore"), "ignored.md\n");
    write_file(&cwd.join(".ignore"), "dotignored.md\n");
    write_file(&cwd.join(".rgignore"), "rgignored.md\n");
    let names = ["kept.md", "ignored.md", "dotignored.md", "rgignored.md"];
    for name in names {
        write_file(&cwd.join(name), "agreement needle\n");
    }

    let core = start_core_in(&cwd);
    let listed = file_listing(&core);
    let matched = rel_paths(&run_search(
        &core,
        opts("agreement needle", false, false, true),
    ));

    for name in names {
        assert_eq!(
            listed.contains(name),
            matched.contains(name),
            "{name}: listed by the walk = {}, matched by the content search = {}; the two \
             disagree on what the project contains. Listing {listed:?}, matches {matched:?}",
            listed.contains(name),
            matched.contains(name)
        );
    }
    assert!(
        !listed.contains("ignored.md") && !matched.contains("ignored.md"),
        "`.gitignore` outside a repository must hide ignored.md from both; listing {listed:?}, \
         matches {matched:?}"
    );
    for name in ["kept.md", "dotignored.md", "rgignored.md"] {
        assert!(
            listed.contains(name) && matched.contains(name),
            "{name} must be in both the listing and the matches, since neither reads `.ignore` \
             or `.rgignore`; listing {listed:?}, matches {matched:?}"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// (16) The Markdown-only search matches a file of every extension the pinned Neovim's filetype
/// detection names `markdown`, in any case, and no other file. The names are written out here
/// rather than taken from core, so a list that loses an extension fails.
#[test]
fn markdown_mode_searches_every_markdown_extension() {
    let Some(_rg) = common::rg_bin_or_skip() else {
        return;
    };
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = temp_cwd();

    let markdown = [
        "a.md",
        "b.markdown",
        "c.mdown",
        "d.mkd",
        "e.mkdn",
        "f.mdwn",
        "G.MD",
    ];
    for name in markdown.iter().chain(["h.txt"].iter()) {
        write_file(&cwd.join(name), "extension needle\n");
    }

    let core = start_core_in(&cwd);
    let found = rel_paths(&run_search(
        &core,
        opts("extension needle", false, false, false),
    ));
    let expected: BTreeSet<String> = markdown.iter().map(|n| n.to_string()).collect();
    assert_eq!(
        found,
        expected,
        "the Markdown-only search must match exactly the Markdown files; missing {:?}, extra {:?}",
        expected.difference(&found).collect::<Vec<_>>(),
        found.difference(&expected).collect::<Vec<_>>()
    );

    core.shutdown().expect("shutdown should be Ok");
}

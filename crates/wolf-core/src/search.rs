//! The ripgrep-backed, streaming CONTENT search and its [`SearchSession`].
//!
//! A [`SearchSession`] is the sidebar search panel's view of "every line under
//! the search root that matches the query". It is created by
//! [`crate::api::WolfCore::start_search`], which spawns pinned `rg --json`
//! subprocesses and streams their JSON match events into a versioned snapshot
//! behind a lock — the exact shape of [`crate::files::FileSearch`]'s traversal,
//! with the `ignore`-crate walk swapped for `rg`.
//!
//! ## Shape (mirrors [`crate::files`])
//!
//! The collected matches live in a [`SearchState`] behind a single
//! [`parking_lot::RwLock`]. The streaming task takes the *write* lock only to
//! append a finished file's matches (and bump [`SearchState::version`]), never
//! holding it across IO or the wake callback. Readers take an *owned* read guard via
//! [`SearchSession::read`] (owning an `Arc` clone of the lock), so the guard's
//! lifetime is independent of the [`SearchSession`].
//!
//! Matches accumulate in rg EMISSION order (per-file grouped, ascending line
//! within a file, but not cross-file sorted); the display order is imposed later,
//! at projection time, by [`crate::search_tree::project`]. Dropping (or
//! [`SearchSession::cancel`]-ing) a session kills the running rg subprocess, even
//! one the worker spawns after the cancel, and rg's exit ends the worker's read, so
//! a search that has printed nothing stops too. The worker reaps rg either way. A
//! search of a git working tree runs its batches one rg at a time, and a drop also
//! stops the listing that feeds them.
//!
//! Outside a git working tree one rg walks the root under the walk's ignore rules,
//! [`crate::files::PROJECT_IGNORE`], so dot-directories such as `.github/` are
//! searched, `.gitignore` applies outside a repository too, and `.ignore` and
//! `.rgignore` do not; and it never descends into the directories the walk prunes
//! ([`crate::files::EXCLUDED_DIR_NAMES`]: `.git/` and `.wolf/`). In a git working
//! tree the search lists the project as a file search does and runs rg over the
//! listed paths, in batches (`specs/project-files.md#6-content-search`).
//!
//! rg applies no glob, size limit or ignore file to a path it is given, so for a
//! listed file core applies the Markdown-only filter and [`SEARCH_MAX_FILESIZE`]
//! itself. A listed file whose `end` event reports a binary offset shows no match.
//!
//! ## Non-UTF-8 limitation
//!
//! rg emits a path/line as a `{"bytes": …}` object (base64) rather than
//! `{"text": …}` when it is not valid UTF-8. This module deserializes only the
//! `text` form and SKIPS any event whose required text is absent (a documented
//! limitation — no base64 dependency), so a non-UTF-8 file or line simply does
//! not appear in the results.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use parking_lot::{ArcRwLockReadGuard, Mutex, RawRwLock, RwLock};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::files::{EndHook, FileEntry, SearchBounds};
use crate::search_tree::{SearchProjection, SearchProjectionCache};
use crate::shared::WakeFn;

/// The most matching lines a search keeps. Once a file's matches would take the search past
/// it, rg is stopped at that file's `end` event and [`SearchState::truncated`] is set.
pub const SEARCH_MAX_MATCHES: usize = 2_000;

/// The largest file, in bytes, a search reads: passed to a walk's rg as `--max-filesize`,
/// and compared with a listed file's length, so a file larger than it is skipped.
pub const SEARCH_MAX_FILESIZE: u64 = 10 * 1024 * 1024;

/// The most bytes of path arguments one rg run over listed files takes, counting each path's
/// length plus 9, for its NUL and its argument pointer. Overridable via `WOLF_RG_BATCH_BYTES`.
pub(crate) const RG_BATCH_BYTES: usize = 256 * 1024;

/// `WOLF_RG_BATCH_BYTES` when it trims and parses to a count above zero, else
/// [`RG_BATCH_BYTES`], the guard of [`SearchBounds::from_env`].
pub(crate) fn batch_bytes_from_env() -> usize {
    std::env::var("WOLF_RG_BATCH_BYTES")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(RG_BATCH_BYTES)
}

/// What a search needs beside its root and options, resolved on the calling thread.
pub(crate) struct SearchSetup {
    /// The pinned `rg` binary.
    pub(crate) rg: PathBuf,
    /// The bounds of the listing a search of a git working tree reads, which bound only its
    /// fallback walk.
    pub(crate) bounds: SearchBounds,
    /// The batch budget, [`RG_BATCH_BYTES`] unless overridden.
    pub(crate) batch_bytes: usize,
}

/// The characters a stored [`SearchMatch::line_text`] keeps on each side of its
/// first match, which is itself cut to that many characters.
pub const SEARCH_LINE_CONTEXT: usize = 512;

/// The knobs that shape a single content search, set by the search panel's text
/// field and its toggle buttons.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchOptions {
    /// The search text (a literal when `use_regex` is `false`, else a regex).
    pub query: String,
    /// `true` treats [`query`](Self::query) as a regular expression; `false`
    /// treats it literally (rg `-F`).
    pub use_regex: bool,
    /// `true` matches case-sensitively (rg `-s`); `false` matches
    /// case-insensitively (rg `-i`). A front-end may seed it from nvim's
    /// `ignorecase`.
    pub case_sensitive: bool,
    /// `true` searches every file the search covers; `false` (the default) restricts
    /// that set to the names ending in one of [`crate::markdown::MARKDOWN_EXTENSIONS`],
    /// in any case.
    pub all_files: bool,
}

/// One matching line found by the search: its file (absolute + `/`-separated
/// relative path), the 1-based `line_number`, the 0-based byte `column` of the
/// first submatch in the file's line, the matched line (trailing newline stripped,
/// and cut to a window around the first match when long), and the byte
/// `[start, end)` ranges of every submatch within that stored `line_text`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchMatch {
    /// Absolute path to the file containing the match (used to issue `open_at`).
    pub abs_path: PathBuf,
    /// The file's `/`-separated path relative to the search root (the display /
    /// sort key). Falls back to the absolute path when not under the root.
    pub rel_path: String,
    /// 1-based line number of the match (rg's `line_number`).
    pub line_number: u64,
    /// 0-based byte column of the FIRST submatch (rg's first submatch `start`) in
    /// the file's line, not in [`line_text`](Self::line_text), because it feeds
    /// `open_at`.
    pub column: u32,
    /// The matched line with any trailing `\n` / `\r\n` stripped, or, when the
    /// line is longer than the window, the window of at most
    /// [`SEARCH_LINE_CONTEXT`] characters each side of the first match.
    pub line_text: String,
    /// Byte `[start, end)` ranges of every submatch within
    /// [`line_text`](Self::line_text), clamped to it, with empty ranges dropped.
    pub match_ranges: Vec<(u32, u32)>,
}

/// The collected state of a [`SearchSession`]: the matches found so far, whether
/// rg has finished, an optional error string, and a monotonic `version` bumped on
/// every change. Mirrors [`crate::files::FileSearchState`] (minus `seen`).
pub struct SearchState {
    /// All matches collected so far, in rg emission order (sorted for display at
    /// projection time by [`crate::search_tree::project`]).
    pub matches: Vec<SearchMatch>,
    /// `true` once every rg run of the search has finished (or none will run).
    pub complete: bool,
    /// A human-readable error (rg failed to spawn, exited abnormally, or
    /// `WOLF_RG_BIN` was unset) — set alongside `complete`.
    pub error: Option<String>,
    /// Monotonic version, bumped on each append so readers can detect changes.
    pub version: u64,
    /// `true` when rg found a matching line past [`SEARCH_MAX_MATCHES`], counted
    /// across every rg run of the search, and was stopped. A file skipped for
    /// exceeding [`SEARCH_MAX_FILESIZE`] does not set it.
    pub truncated: bool,
}

impl SearchState {
    /// A fresh, empty state (`version = 1`, `complete = false`).
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            matches: Vec::new(),
            complete: false,
            error: None,
            version: 1,
            truncated: false,
        }
    }

    /// An immediately-COMPLETE state carrying `error` (used when rg cannot run at
    /// all, e.g. `WOLF_RG_BIN` unset).
    #[must_use]
    pub(crate) fn errored(error: String) -> Self {
        Self {
            matches: Vec::new(),
            complete: true,
            error: Some(error),
            version: 1,
            truncated: false,
        }
    }
}

/// An owned read guard over a [`SearchState`].
///
/// Owns an `Arc` clone of the lock (so its lifetime is independent of the
/// [`SearchSession`]); `Deref`s to [`SearchState`] so callers read
/// `guard.matches`, `guard.complete`, `guard.error`, and `guard.version`
/// directly. Mirrors [`crate::files::FileSearchReadGuard`].
pub struct SearchReadGuard {
    guard: ArcRwLockReadGuard<RawRwLock, SearchState>,
}

impl std::ops::Deref for SearchReadGuard {
    type Target = SearchState;

    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

/// The shared handles a [`SearchSession`] and its background streaming task both
/// hold: the result `state`, the `cancel` flag, the `child` slot (the running rg
/// process, so a cancel can kill it) and the `stop_listing` flag. Grouped so
/// [`spawn_search`] and [`SearchSession::from_parts`] take one value instead of
/// parallel args.
#[derive(Clone)]
pub(crate) struct SearchHandles {
    pub(crate) state: Arc<RwLock<SearchState>>,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) child: Arc<Mutex<Option<std::process::Child>>>,
    /// Set when the search ends, by a cancel or by the worker, so that a search of a
    /// git working tree stops listing.
    pub(crate) stop_listing: Arc<AtomicBool>,
}

impl SearchHandles {
    /// Fresh handles over `state`, with no rg running and nothing cancelled.
    pub(crate) fn new(state: SearchState) -> Self {
        Self {
            state: Arc::new(RwLock::new(state)),
            cancel: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
            stop_listing: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// A live content-search session: the shared result state, a cancel flag, a
/// slot holding the rg child (so a cancel can kill it), and the cache behind
/// [`projection`](Self::projection), the capped rows a panel draws.
///
/// Dropping a [`SearchSession`] cancels its streaming task AND kills the rg
/// subprocess (see the [module docs](crate::search)), so closing the panel, or starting a
/// new search, stops the old rg promptly.
pub struct SearchSession {
    handles: SearchHandles,
    projection: Mutex<SearchProjectionCache>,
    end: EndHook,
}

impl SearchSession {
    /// Assembles a [`SearchSession`] from its shared [`SearchHandles`] (the
    /// streaming task having already been spawned against the same handles).
    pub(crate) fn from_parts(handles: SearchHandles) -> Self {
        Self::with_end(handles, EndHook::default())
    }

    /// [`from_parts`](Self::from_parts) with `end`, run on the first cancel or the drop.
    pub(crate) fn with_end(handles: SearchHandles, end: EndHook) -> Self {
        Self {
            handles,
            projection: Mutex::new(SearchProjectionCache::new()),
            end,
        }
    }

    /// The current version capped at [`crate::SEARCH_MAX_ROWS`] line rows and windowed to
    /// `budget` characters, clamped to [`crate::SEARCH_MAX_BUDGET`] so that no budget shows a
    /// cut line's stored window whole, without its ellipsis. It is built at most once per version
    /// and clamped budget, under the state's read lock, and every read shares it until either
    /// changes.
    #[must_use]
    pub fn projection(&self, budget: usize) -> Arc<SearchProjection> {
        let state = self.handles.state.read();
        self.projection.lock().projection_for(&state, budget)
    }

    /// Reads the current search state (matches / complete / error / version).
    #[must_use]
    pub fn read(&self) -> SearchReadGuard {
        SearchReadGuard {
            guard: self.handles.state.read_arc(),
        }
    }

    /// Cancels the streaming task, stops its listing, and kills the running rg
    /// subprocess, or, when the worker has yet to publish it, has the worker kill it
    /// as it does. Idempotent; also fired on `Drop`.
    pub fn cancel(&self) {
        self.handles.cancel.store(true, Ordering::SeqCst);
        self.handles.stop_listing.store(true, Ordering::SeqCst);
        if let Some(child) = self.handles.child.lock().as_mut() {
            let _ = child.kill();
        }
        self.end.run();
    }
}

impl Drop for SearchSession {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Spawns the streaming content search of `root` onto the tokio runtime `handle`.
///
/// The `rg` subprocesses and their line-oriented stdout reads are blocking IO, so the search
/// runs on `spawn_blocking`. When `root` lies in a git working tree whose repository opens, a
/// lister on its own blocking task lists the project as a file search does, and `rg` runs over
/// the listed files the search reads, in batches of at most [`SearchSetup::batch_bytes`] of
/// arguments, one at a time. Elsewhere one `rg` walks `root`.
///
/// rg's JSON match events are parsed, and a file's matches are appended to `state` at its `end`
/// event, bumping `version` and calling `wake` after the write lock is dropped. `cancel` is
/// checked under the child slot's lock as each child is published (killing it), then on each
/// line (breaking and killing the child), and before each batch. When the search ends
/// `stop_listing` is set, `complete` is set (unless cancelled), the first abnormal exit or spawn
/// error is recorded in `state.error`, and a final `wake` fires. At the `end` event of a file
/// whose matches would take the search past [`SEARCH_MAX_MATCHES`], rg is killed and `truncated`
/// set instead; that stop is complete and records no error. Analog of
/// [`crate::files::spawn_traversal`].
pub(crate) fn spawn_search(
    root: PathBuf,
    opts: SearchOptions,
    setup: SearchSetup,
    handles: &SearchHandles,
    wake: WakeFn,
    handle: tokio::runtime::Handle,
) {
    let handles = handles.clone();
    let lister = handle.clone();
    handle.spawn_blocking(move || {
        tracing::debug!(root = %root.display(), query = %opts.query, "spawn_search running rg");

        let listed = crate::git_listing::discover(&root).is_some();
        let mut kept: usize = 0;
        let mut capped = false;
        let mut error: Option<String> = None;
        if listed {
            let (tx, rx) = mpsc::channel::<PathBuf>();
            {
                let root = root.clone();
                let opts = opts.clone();
                let bounds = setup.bounds.clone();
                let stop_listing = handles.stop_listing.clone();
                lister.spawn_blocking(move || {
                    let emit = |entry: FileEntry, len: u64| {
                        if !reads_listed(&opts, &entry.path, len) {
                            return;
                        }
                        if let Ok(rel) = entry.path.strip_prefix(&root) {
                            let _ = tx.send(rel.to_path_buf());
                        }
                    };
                    crate::files::list_files(
                        &root,
                        &bounds,
                        &stop_listing,
                        &mut HashSet::new(),
                        emit,
                    );
                });
            }

            let mut left: Option<PathBuf> = None;
            loop {
                let first = match left.take() {
                    Some(path) => path,
                    None => match rx.recv() {
                        Ok(path) => path,
                        Err(_) => break,
                    },
                };
                if handles.cancel.load(Ordering::SeqCst) {
                    break;
                }
                let mut cost = arg_cost(&first);
                let mut batch = vec![first];
                while let Ok(path) = rx.try_recv() {
                    if cost + arg_cost(&path) > setup.batch_bytes {
                        left = Some(path);
                        break;
                    }
                    cost += arg_cost(&path);
                    batch.push(path);
                }

                let mut cmd = rg_command(&setup.rg, &opts);
                cmd.arg("--no-mmap").arg("-e").arg(&opts.query);
                cmd.arg("--").args(&batch).current_dir(&root);
                let run = run_rg(cmd, &root, true, &mut kept, &handles, &wake);
                let stop = run.capped || (run.error.is_some() && !run.summarized);
                error = error.or(run.error);
                capped = run.capped;
                if stop {
                    break;
                }
            }
        } else {
            let mut cmd = rg_command(&setup.rg, &opts);
            cmd.args(crate::files::PROJECT_IGNORE.rg_args());
            cmd.arg("--max-filesize")
                .arg(SEARCH_MAX_FILESIZE.to_string());
            if !opts.all_files {
                for ext in crate::markdown::MARKDOWN_EXTENSIONS {
                    cmd.arg("--iglob").arg(format!("*.{ext}"));
                }
            }
            // Each matches the directory itself, so rg prunes the subtree before an include glob sees
            // a file, though rg applies every `--iglob` after every `--glob`.
            for name in crate::files::EXCLUDED_DIR_NAMES {
                cmd.arg("--glob").arg(format!("!{name}"));
            }
            cmd.arg("-e").arg(&opts.query);
            cmd.arg("--").arg(&root);
            let run = run_rg(cmd, &root, false, &mut kept, &handles, &wake);
            capped = run.capped;
            error = run.error;
        }

        handles.stop_listing.store(true, Ordering::SeqCst);
        let complete = !handles.cancel.load(Ordering::SeqCst);
        finalize(&handles.state, complete, capped, error);
        wake();
    });
}

/// The `rg` command both kinds of search start from: JSON output, no configuration file, the
/// query's literal and case switches, and piped output.
fn rg_command(rg: &Path, opts: &SearchOptions) -> Command {
    let mut cmd = Command::new(rg);
    cmd.arg("--json").arg("--no-config");
    if !opts.use_regex {
        cmd.arg("-F");
    }
    if opts.case_sensitive {
        cmd.arg("-s");
    } else {
        cmd.arg("-i");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

/// What `path` costs a batch's [`SearchSetup::batch_bytes`]: its length, its NUL and its
/// argument pointer.
fn arg_cost(path: &Path) -> usize {
    path.as_os_str().len() + 9
}

/// What one `rg` run of a search came to.
struct RgRun {
    /// The run stopped at [`SEARCH_MAX_MATCHES`].
    capped: bool,
    /// `rg` printed its `summary`, so it searched every path it was given.
    summarized: bool,
    /// The run's spawn error or abnormal exit, as [`SearchState::error`] shows it.
    error: Option<String>,
}

/// Runs `cmd`, one `rg` of a search of `root`, and appends each file's matches to the state
/// at its `end` event, counting them in `kept`, the search's matches so far.
///
/// With `drop_binary`, a file whose `end` reports a binary offset shows no match. The run kills
/// `rg` at a cancel, or at the `end` of a file whose matches would take the search past
/// [`SEARCH_MAX_MATCHES`], and otherwise classifies `rg`'s exit.
fn run_rg(
    mut cmd: Command,
    root: &Path,
    drop_binary: bool,
    kept: &mut usize,
    handles: &SearchHandles,
    wake: &WakeFn,
) -> RgRun {
    let mut run = RgRun {
        capped: false,
        summarized: false,
        error: None,
    };
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            run.error = Some(format!("failed to spawn rg: {e}"));
            return run;
        }
    };

    let stdout = child.stdout.take();
    // Drain rg's stderr to tracing (mirrors the nvim stderr drain).
    if let Some(stderr) = child.stderr.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    tracing::debug!(target: "rg_stderr", "{line}");
                }
            }
        });
    }
    // Checked under the lock cancel() takes, so a cancel before the publish kills rg here
    // and one after it finds rg to kill. rg's exit ends the read below either way.
    let mut slot = handles.child.lock();
    if handles.cancel.load(Ordering::SeqCst) {
        let _ = child.kill();
    }
    *slot = Some(child);
    drop(slot);

    let mut pending: Vec<SearchMatch> = Vec::new();
    if let Some(stdout) = stdout {
        for line in BufReader::new(stdout).lines() {
            if handles.cancel.load(Ordering::SeqCst) {
                if let Some(child) = handles.child.lock().as_mut() {
                    let _ = child.kill();
                }
                break;
            }
            let Ok(line) = line else {
                break;
            };
            match parse_rg_line(&line) {
                Some(RgEvent::Match(m)) => {
                    if pending.len() <= SEARCH_MAX_MATCHES - *kept {
                        pending.extend(match_from_event(root, &m));
                    }
                }
                Some(RgEvent::End(end)) => {
                    if drop_binary && end.binary_offset.is_some() {
                        pending.clear();
                    }
                    let mut file: Vec<SearchMatch> = Vec::with_capacity(pending.len());
                    for sm in pending.drain(..) {
                        if *kept == SEARCH_MAX_MATCHES {
                            run.capped = true;
                            break;
                        }
                        *kept += 1;
                        file.push(sm);
                    }
                    if !file.is_empty() {
                        append_batch(&handles.state, &mut file);
                        wake();
                    }
                    if run.capped {
                        if let Some(child) = handles.child.lock().as_mut() {
                            let _ = child.kill();
                        }
                        break;
                    }
                }
                Some(RgEvent::Summary(_)) => run.summarized = true,
                _ => {}
            }
        }
    }

    // Classify rg's exit (0 = matches, 1 = none, >= 2 = error), except after a cancel (left
    // incomplete) or a cap stop, which killed rg; both leave no error.
    let cancelled = handles.cancel.load(Ordering::SeqCst);
    if let Some(mut child) = handles.child.lock().take() {
        match child.wait() {
            Ok(status) if !cancelled && !run.capped => match status.code() {
                Some(0) | Some(1) => {}
                Some(code) => run.error = Some(format!("rg exited with code {code}")),
                None => run.error = Some("rg terminated by signal".to_string()),
            },
            Ok(_) => {}
            Err(e) => run.error = Some(format!("failed to wait on rg: {e}")),
        }
    }
    run
}

/// Whether `path`'s file name ends, in any case, in a `.` and one of
/// [`crate::markdown::MARKDOWN_EXTENSIONS`], as `rg --iglob '*.<ext>'` matches a name.
fn is_markdown_name(path: &Path) -> bool {
    let name = path.file_name().map_or(&b""[..], OsStr::as_bytes);
    crate::markdown::MARKDOWN_EXTENSIONS.iter().any(|ext| {
        let ext = ext.as_bytes();
        name.len() > ext.len()
            && name[name.len() - ext.len() - 1] == b'.'
            && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext)
    })
}

/// Whether a search with `opts` reads the listed file at `path`, `len` bytes long. `rg` applies
/// neither `--max-filesize` nor a glob to a path it is given, so core applies both.
fn reads_listed(opts: &SearchOptions, path: &Path, len: u64) -> bool {
    len <= SEARCH_MAX_FILESIZE && (opts.all_files || is_markdown_name(path))
}

/// Appends `batch` (draining it) to the shared state and bumps `version`. The
/// write lock is held only for this short, IO-free critical section and never
/// across a wake. Mirrors [`crate::files`]'s `append_batch`.
fn append_batch(state: &Arc<RwLock<SearchState>>, batch: &mut Vec<SearchMatch>) {
    let mut guard = state.write();
    guard.matches.append(batch);
    guard.version += 1;
}

/// The final update: bumps `version`, marks the search finished when `complete`,
/// sets `truncated`, and records `error` if any.
fn finalize(
    state: &Arc<RwLock<SearchState>>,
    complete: bool,
    truncated: bool,
    error: Option<String>,
) {
    let mut guard = state.write();
    guard.version += 1;
    guard.truncated = truncated;
    if complete {
        guard.complete = true;
    }
    if error.is_some() {
        guard.error = error;
    }
}

/// Builds the `/`-separated display path for `path`: relative to `root` when under
/// it, otherwise the full path string as a fallback. Mirrors
/// [`crate::files`]'s `display_for`.
fn display_for(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// Strips a single trailing `\n` (and a preceding `\r`) from a matched line.
fn strip_newline(s: &str) -> &str {
    s.strip_suffix('\n')
        .map_or(s, |t| t.strip_suffix('\r').unwrap_or(t))
}

/// Cuts `line` to at most [`SEARCH_LINE_CONTEXT`] characters each side of the first
/// of `ranges` (that range itself cut to as many), on char boundaries, and re-bases
/// `ranges` into the window, dropping those left empty. A line inside the window
/// comes back whole. `ranges` must lie within `line`.
fn line_window(line: &str, ranges: &[(u32, u32)]) -> (String, Vec<(u32, u32)>) {
    let mut boundaries: Vec<usize> = line.char_indices().map(|(i, _)| i).collect();
    boundaries.push(line.len());
    let char_count = boundaries.len() - 1;
    let (first_start, first_end) = ranges.first().copied().unwrap_or((0, 0));
    let a = boundaries.partition_point(|&b| b < first_start as usize);
    let b = boundaries.partition_point(|&b| b < first_end as usize);
    let start_char = a.saturating_sub(SEARCH_LINE_CONTEXT);
    let end_char = (b.min(a + SEARCH_LINE_CONTEXT) + SEARCH_LINE_CONTEXT).min(char_count);
    let (lo, hi) = (boundaries[start_char] as u32, boundaries[end_char] as u32);
    let rebased = ranges
        .iter()
        .map(|&(s, e)| (s.max(lo) - lo, e.min(hi).saturating_sub(lo)))
        .filter(|&(s, e)| s < e)
        .collect();
    (line[lo as usize..hi as usize].to_string(), rebased)
}

// --- rg --json event model -------------------------------------------------

/// A ripgrep `--json` event (a single newline-delimited JSON object).
///
/// Only [`Match`](RgEvent::Match) carries data we keep; [`Begin`](RgEvent::Begin) /
/// [`End`](RgEvent::End) drive per-file grouping/flush, and
/// [`Summary`](RgEvent::Summary) / [`Context`](RgEvent::Context) are decoded (so a
/// well-formed stream never errors) but ignored.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
// Begin/Summary/Context payloads are decoded (so a well-formed stream never
// errors) but only Match/End are consumed; the inline tests DO read Begin/Summary.
#[allow(dead_code)]
enum RgEvent {
    Begin(RgBegin),
    Match(RgMatch),
    End(RgEnd),
    Summary(Value),
    Context(Value),
}

/// The `begin` event payload (the file about to be searched).
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct RgBegin {
    path: RgText,
}

/// The `match` event payload: the file, the matched line, its 1-based line number,
/// and the per-submatch byte ranges.
#[derive(Debug, Deserialize)]
struct RgMatch {
    path: RgText,
    lines: RgText,
    line_number: Option<u64>,
    #[serde(default)]
    #[allow(dead_code)]
    absolute_offset: u64,
    submatches: Vec<RgSubmatch>,
}

/// The `end` event payload (per-file trailer), which publishes the file's matches.
#[derive(Debug, Deserialize)]
struct RgEnd {
    /// The offset of the file's first NUL byte, when rg found the file binary.
    #[serde(default)]
    binary_offset: Option<u64>,
}

/// One submatch within a matched line: the matched text and its byte `[start,
/// end)` offsets into the line's `text`.
#[derive(Debug, Deserialize)]
struct RgSubmatch {
    #[serde(rename = "match")]
    #[allow(dead_code)]
    text: RgText,
    start: usize,
    end: usize,
}

/// rg's "arbitrary data" wrapper. We deserialize ONLY the `text` form; a
/// non-UTF-8 `{"bytes": …}` payload leaves `text = None` and the event is skipped.
#[derive(Debug, Deserialize)]
struct RgText {
    text: Option<String>,
}

/// Parses one rg `--json` line into an [`RgEvent`], returning `None` on any JSON
/// error (a malformed / partial line is skipped rather than aborting the stream).
fn parse_rg_line(line: &str) -> Option<RgEvent> {
    serde_json::from_str(line).ok()
}

/// Builds a [`SearchMatch`] from a decoded `match` event, or `None` when a
/// required field is missing (non-UTF-8 path/line -> no `text`; missing
/// `line_number`).
fn match_from_event(root: &Path, m: &RgMatch) -> Option<SearchMatch> {
    let path_text = m.path.text.as_deref()?;
    let raw_line = m.lines.text.as_deref()?;
    let line_number = m.line_number?;

    let line = strip_newline(raw_line);
    let len = line.len();
    let abs_path = root.join(path_text);
    let rel_path = display_for(root, &abs_path);
    // Clamped and filtered before `line_window`, so a range with no text in the line never
    // centers the window: a leading `^` or a CRLF line's `\r` would.
    let ranges: Vec<(u32, u32)> = m
        .submatches
        .iter()
        .map(|s| (s.start.min(len) as u32, s.end.min(len) as u32))
        .filter(|&(start, end)| start < end)
        .collect();
    let (line_text, match_ranges) = line_window(line, &ranges);
    let column = m.submatches.first().map_or(0, |s| s.start.min(len) as u32);

    Some(SearchMatch {
        abs_path,
        rel_path,
        line_number,
        column,
        line_text,
        match_ranges,
    })
}

#[cfg(test)]
mod tests {
    //! Inline unit tests for the PRIVATE rg-JSON parse functions (`parse_rg_line`
    //! / `match_from_event`). The PUBLIC pure projection/display fns
    //! (`project` / `file_label` / `context_window`) are covered by the external
    //! `tests/search_projection.rs`; these cover only the private parse + skip
    //! cases that are inseparable from this module.

    use super::*;

    /// A canonical `begin` line decodes to the `Begin` variant with its path.
    #[test]
    fn parse_begin_event() {
        let line = r#"{"type":"begin","data":{"path":{"text":"foo.md"}}}"#;
        match parse_rg_line(line) {
            Some(RgEvent::Begin(b)) => assert_eq!(b.path.text.as_deref(), Some("foo.md")),
            other => panic!("expected Begin, got {other:?}"),
        }
    }

    /// A canonical `match` line decodes to the `Match` variant.
    #[test]
    fn parse_match_event() {
        let line = r#"{"type":"match","data":{"path":{"text":"foo.md"},"lines":{"text":"the needle is here\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":"needle"},"start":4,"end":10}]}}"#;
        match parse_rg_line(line) {
            Some(RgEvent::Match(m)) => {
                assert_eq!(m.line_number, Some(1));
                assert_eq!(m.submatches.len(), 1);
            }
            other => panic!("expected Match, got {other:?}"),
        }
    }

    /// The `end` and `summary` events decode without error.
    #[test]
    fn parse_end_and_summary_events() {
        let end =
            r#"{"type":"end","data":{"path":{"text":"foo.md"},"binary_offset":null,"stats":{}}}"#;
        assert!(matches!(parse_rg_line(end), Some(RgEvent::End(_))));

        let summary = r#"{"type":"summary","data":{"elapsed_total":{"secs":0},"stats":{}}}"#;
        assert!(matches!(parse_rg_line(summary), Some(RgEvent::Summary(_))));
    }

    /// A malformed / non-JSON line yields `None`.
    #[test]
    fn parse_malformed_line_is_none() {
        assert!(parse_rg_line("not json at all").is_none());
        assert!(parse_rg_line("{").is_none());
        assert!(parse_rg_line("").is_none());
    }

    /// `match_from_event` collects one submatch into a single byte range, sets
    /// `column` to its start, and strips the trailing `\n`.
    #[test]
    fn match_from_event_single_submatch_lf() {
        let m = decode_match(
            r#"{"type":"match","data":{"path":{"text":"/root/a.md"},"lines":{"text":"the needle is here\n"},"line_number":3,"absolute_offset":0,"submatches":[{"match":{"text":"needle"},"start":4,"end":10}]}}"#,
        );
        let sm = match_from_event(Path::new("/root"), &m).expect("match should convert");
        assert_eq!(sm.rel_path, "a.md", "rel_path is relative to the root");
        assert_eq!(sm.abs_path, PathBuf::from("/root/a.md"));
        assert_eq!(sm.line_number, 3);
        assert_eq!(sm.line_text, "the needle is here", "trailing \\n stripped");
        assert_eq!(sm.column, 4, "column is the first submatch start");
        assert_eq!(sm.match_ranges, vec![(4, 10)]);
    }

    /// Multiple submatches produce multiple ranges; `column` is the FIRST start.
    #[test]
    fn match_from_event_multi_submatch() {
        let m = decode_match(
            r#"{"type":"match","data":{"path":{"text":"/root/b.md"},"lines":{"text":"needle and needle\n"},"line_number":2,"absolute_offset":0,"submatches":[{"match":{"text":"needle"},"start":0,"end":6},{"match":{"text":"needle"},"start":11,"end":17}]}}"#,
        );
        let sm = match_from_event(Path::new("/root"), &m).expect("match should convert");
        assert_eq!(sm.match_ranges, vec![(0, 6), (11, 17)]);
        assert_eq!(sm.column, 0, "column is the first submatch start");
    }

    /// A CRLF line strips both `\r` and `\n`; the submatch byte ranges (which
    /// index before the newline) stay correct.
    #[test]
    fn match_from_event_strips_crlf() {
        let m = decode_match(
            r#"{"type":"match","data":{"path":{"text":"/root/c.md"},"lines":{"text":"ab needle\r\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":"needle"},"start":3,"end":9}]}}"#,
        );
        let sm = match_from_event(Path::new("/root"), &m).expect("match should convert");
        assert_eq!(sm.line_text, "ab needle", "\\r\\n stripped");
        assert_eq!(sm.match_ranges, vec![(3, 9)]);
    }

    /// A path OUTSIDE the root falls back to the absolute path string as rel_path.
    #[test]
    fn match_from_event_absolute_fallback() {
        let m = decode_match(
            r#"{"type":"match","data":{"path":{"text":"/other/d.md"},"lines":{"text":"needle\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":"needle"},"start":0,"end":6}]}}"#,
        );
        let sm = match_from_event(Path::new("/root"), &m).expect("match should convert");
        assert_eq!(
            sm.rel_path, "/other/d.md",
            "non-root path keeps its absolute string"
        );
    }

    /// A non-UTF-8 path (a `{"bytes": …}` payload, so no `text`) is SKIPPED.
    #[test]
    fn match_from_event_non_utf8_path_is_skipped() {
        let m = decode_match(
            r#"{"type":"match","data":{"path":{"bytes":"AAAA"},"lines":{"text":"needle\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":"needle"},"start":0,"end":6}]}}"#,
        );
        assert!(
            match_from_event(Path::new("/root"), &m).is_none(),
            "a non-UTF-8 path has no text and is skipped"
        );
    }

    /// A non-UTF-8 LINE (no `text`) is also SKIPPED.
    #[test]
    fn match_from_event_non_utf8_line_is_skipped() {
        let m = decode_match(
            r#"{"type":"match","data":{"path":{"text":"/root/e.md"},"lines":{"bytes":"AAAA"},"line_number":1,"absolute_offset":0,"submatches":[]}}"#,
        );
        assert!(
            match_from_event(Path::new("/root"), &m).is_none(),
            "a non-UTF-8 line has no text and is skipped"
        );
    }

    /// A range rg reports past the stripped line is clamped to it, and one left
    /// empty is dropped: pinned rg 15.2.0 reports `\r` on `hello world\r\n` as
    /// `start` 11, `end` 12, and `^` as `start` 0, `end` 0. `column` keeps rg's start.
    #[test]
    fn match_from_event_drops_ranges_left_empty() {
        let cr = decode_match(
            r#"{"type":"match","data":{"path":{"text":"/root/c.md"},"lines":{"text":"hello world\r\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":"\r"},"start":11,"end":12}]}}"#,
        );
        let sm = match_from_event(Path::new("/root"), &cr).expect("match should convert");
        assert_eq!(sm.line_text, "hello world", "\\r\\n stripped");
        assert_eq!(
            sm.match_ranges,
            Vec::<(u32, u32)>::new(),
            "the `\\r` range is empty once clamped to the line, so it is dropped"
        );
        assert_eq!(sm.column, 11, "column is rg's first submatch start");

        let caret = decode_match(
            r#"{"type":"match","data":{"path":{"text":"/root/c.md"},"lines":{"text":"hello world\r\n"},"line_number":1,"absolute_offset":0,"submatches":[{"match":{"text":""},"start":0,"end":0}]}}"#,
        );
        let sm = match_from_event(Path::new("/root"), &caret).expect("match should convert");
        assert_eq!(sm.line_text, "hello world", "\\r\\n stripped");
        assert_eq!(
            sm.match_ranges,
            Vec::<(u32, u32)>::new(),
            "the empty `^` range is dropped"
        );
        assert_eq!(sm.column, 0, "column is rg's first submatch start");
    }

    /// A `match` event missing `line_number` is SKIPPED.
    #[test]
    fn match_from_event_missing_line_number_is_skipped() {
        let m = decode_match(
            r#"{"type":"match","data":{"path":{"text":"/root/f.md"},"lines":{"text":"needle\n"},"absolute_offset":0,"submatches":[{"match":{"text":"needle"},"start":0,"end":6}]}}"#,
        );
        assert!(
            match_from_event(Path::new("/root"), &m).is_none(),
            "a match without line_number is skipped"
        );
    }

    /// Helper: decode a `match` line into its inner [`RgMatch`], panicking on any
    /// other variant.
    fn decode_match(line: &str) -> RgMatch {
        match parse_rg_line(line) {
            Some(RgEvent::Match(m)) => m,
            other => panic!("expected a Match event, got {other:?}"),
        }
    }
}

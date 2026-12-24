//! A watched file search lists its project once, and still shows a file made between its first
//! listing's start and the watch on its root going live, without waiting for another event.
//!
//! A listing that waits for its root's watch lists once: no re-list follows it (WG3). One that
//! starts before the watch is live is listed again once the watch is, so a file made in between is
//! listed (WG1, and WG2 on macOS). That catch-up lists nothing for a truncated walk (WG5) and, off
//! macOS, for a git listing, whose gap waits for the next event that lists the session again
//! (WG2 on Linux). An unwatched listing never waits for a watch (WG4). On Linux, the inotify
//! queue overflow that a new watch's own add causes re-lists no session that watch's catch-up
//! stands for, and re-lists every other session, whose watch shares the queue (WG6). A git
//! listing whose root's watch is held back still lists again when the repository's state
//! changes, while that watch is held (WG7).
//!
//! Each case but WG6 holds its root's watch back with `WOLF_FS_WATCH_DELAY_MS` and sets how long
//! a listing waits for it with `WOLF_FS_WATCH_WAIT_MS`; WG6 holds nothing back and sets no
//! variable. Every case reads what core did from the `wolf_core::files` events a process-global
//! `tracing` subscriber records: `fs watch live`, `spawn_traversal walking` with
//! `ahead_of_watch`, `catch-up skipped`, `rescanning file search` with `catch_up` and `fs watch
//! overflow` with `own`. Each event is matched by its `root`, as every case has roots of its own.
//! Both variables are read when the core starts, and `WOLF_FS_WATCH` and
//! `WOLF_SEARCH_MAX_ENTRIES` when a search starts, so a case holds [`EnvScope`] from before its
//! core starts until its searches are complete: a served case's server reads the latter two on
//! its own thread.
//!
//! ## Premises about the components
//!
//! - P1: on Linux, a file created before its directory's inotify watch is added sends no event
//!   once the watch is live. WG2 on Linux measures it: were it false, WG2 would find a `rescanning
//!   file search` with `catch_up=false` that listed `gap.md`.
//! - P2: creating an untracked file changes none of the repository-state files a git listing
//!   stamps. WG2 on Linux measures it the same way. No `git` runs in WG2's root once its core
//!   starts.
//! - P3: a global `tracing` subscriber receives the `wolf_core::files` events of every thread,
//!   the blocking pool's and an in-process session server's included. No manifest sets a static
//!   `max_level`.
//! - P4: an FSEvents event for a fixture file written before the watch, which macOS may deliver
//!   late, starts no re-list: every fixture is a created file the listing already holds, and an
//!   event for the root itself is never forwarded. So WG3 and WG5 can assert that no re-list
//!   started at all.
//! - P5: on Linux, notify's recursive add of a tree of `max_queued_events` directories overflows
//!   the inotify queue, as it opens each directory it watches while nothing reads the queue. WG6
//!   measures it: were it false, WG6 would find no `fs watch overflow`.
//! - P6: on Linux, a listing of a tiny repository passes its gate before the recursive add of a
//!   tree of `max_queued_events` directories makes the watch live. WG6 measures it by its
//!   listing's `ahead_of_watch`.
//!
//! | ID | Test |
//! | --- | --- |
//! | WG1 | [`a_file_made_before_a_walked_roots_watch_is_listed`] |
//! | WG1s | [`a_file_made_before_a_walked_roots_watch_is_listed_through_server`] |
//! | WG2 | [`a_file_made_before_a_git_roots_watch`] |
//! | WG2s | [`a_file_made_before_a_git_roots_watch_through_server`] |
//! | WG3 | [`a_listing_that_waits_for_its_watch_lists_once`] |
//! | WG3s | [`a_listing_that_waits_for_its_watch_lists_once_through_server`] |
//! | WG4 | [`an_unwatched_listing_does_not_wait`] |
//! | WG5 | [`a_truncated_walks_catch_up_lists_nothing`] |
//! | WG6 | `a_new_watchs_own_overflow_relists_only_other_sessions`, Linux only |
//! | WG7 | [`a_git_add_relists_while_the_watch_is_held_back`] |
//! | WG7s | [`a_git_add_relists_while_the_watch_is_held_back_through_server`] |

mod common;

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use common::{start_core_at, start_served_at, FlushWaiter, POLL_INTERVAL};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};
use wolf_core::{CoreApi, FileSearch, WakeFn};

/// How long WG1, WG2 and WG5 hold their root's watch back: well past the listing of a tiny tree,
/// so the case can change the tree after the listing is complete and before the watch is live.
const GAP_DELAY: Duration = Duration::from_secs(5);

/// How long WG7 holds its root's watch back: past [`LISTING_TIMEOUT`] and [`EVENT_BOUND`]
/// together, so its watch is still held back when its re-list must have landed.
const HELD_DELAY: Duration = Duration::from_secs(60);

/// How long WG3 holds its root's watch back, which its listing waits out.
const WAIT_DELAY: Duration = Duration::from_secs(1);

/// The wait for the watch WG3 and WG4 set: far past [`EVENT_BOUND`], so a listing that waits it
/// out misses that bound.
const LONG_WAIT: Duration = Duration::from_secs(60);

/// How long a case waits for one of core's events, for a file to be listed, or WG3's search to
/// reach `complete`. It stays under [`LONG_WAIT`].
const EVENT_BOUND: Duration = Duration::from_secs(30);

/// How long a search of a tiny tree gets to reach `complete` when nothing holds it.
const LISTING_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a case waits before a negative assertion: past the rescan debounce, a walk of a tiny
/// tree and at least two of the repository-state poll's `REPO_STATE_POLL`s
/// (`crates/wolf-core/src/files.rs`), so a re-list they start has begun by then.
const SETTLE: Duration = Duration::from_millis(1500);

/// The target of core's file-search events.
const FILES_TARGET: &str = "wolf_core::files";

/// The variable that holds each new watch back, in milliseconds.
const DELAY_VAR: &str = "WOLF_FS_WATCH_DELAY_MS";

/// The variable that bounds a watched listing's wait for its watch, in milliseconds.
const WAIT_VAR: &str = "WOLF_FS_WATCH_WAIT_MS";

/// Every process-global variable a case in this binary sets.
const CASE_VARS: [&str; 4] = [
    DELAY_VAR,
    WAIT_VAR,
    "WOLF_FS_WATCH",
    "WOLF_SEARCH_MAX_ENTRIES",
];

// --- The recorder ----------------------------------------------------------------------------

/// One `wolf_core::files` event the recorder kept.
#[derive(Clone, Debug, Default)]
struct Logged {
    /// The event's message.
    message: String,
    /// Its `root` field, as text, when it has one.
    root: Option<String>,
    /// Its `bool` fields, by name.
    flags: Vec<(&'static str, bool)>,
}

impl Logged {
    /// The value of the `bool` field `name`, when the event has it.
    fn flag(&self, name: &str) -> Option<bool> {
        self.flags.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    }
}

impl Visit for Logged {
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.flags.push((field.name(), value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            "root" => self.root = Some(format!("{value:?}")),
            _ => {}
        }
    }
}

/// Every event the recorder kept, in the order it received them.
static LOGGED: Mutex<Vec<Logged>> = Mutex::new(Vec::new());

/// The process's subscriber: it keeps every `wolf_core::files` event at `DEBUG` or above in
/// [`LOGGED`].
struct Recorder;

impl Subscriber for Recorder {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        meta.target() == FILES_TARGET && *meta.level() <= Level::DEBUG
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut logged = Logged::default();
        event.record(&mut logged);
        LOGGED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(logged);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// Installs [`Recorder`] as the process's subscriber, once. Every case calls it before it starts
/// a core.
fn record_events() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        tracing::subscriber::set_global_default(Recorder)
            .expect("failed to install the recording subscriber; another one was installed first");
    });
}

/// Every recorded event of `root`, in order.
fn logged_for(root: &Path) -> Vec<Logged> {
    let root = root.display().to_string();
    LOGGED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|l| l.root.as_deref() == Some(root.as_str()))
        .cloned()
        .collect()
}

/// Whether `logged` is a `message` event, with the `bool` field `flag.0` at `flag.1` when given.
fn matches(logged: &Logged, message: &str, flag: Option<(&str, bool)>) -> bool {
    logged.message == message && flag.is_none_or(|(name, value)| logged.flag(name) == Some(value))
}

/// How many `message` events of `root` were recorded, with the `bool` field `flag.0` at `flag.1`
/// when given.
fn count(root: &Path, message: &str, flag: Option<(&str, bool)>) -> usize {
    logged_for(root)
        .iter()
        .filter(|l| matches(l, message, flag))
        .count()
}

/// The events of `root`, one per line, for a failure message.
fn log_of(root: &Path) -> String {
    let lines: Vec<String> = logged_for(root)
        .iter()
        .map(|l| {
            let flags: Vec<String> = l.flags.iter().map(|(n, v)| format!(" {n}={v}")).collect();
            format!("  {}{}", l.message, flags.concat())
        })
        .collect();
    if lines.is_empty() {
        "  (none)".to_owned()
    } else {
        lines.join("\n")
    }
}

/// Waits up to [`EVENT_BOUND`] for a `message` event of `root`, with the `bool` field `flag.0`
/// at `flag.1` when given. Panics with `meaning`, what a timeout means, and the root's events.
fn wait_for_event(root: &Path, message: &str, flag: Option<(&str, bool)>, meaning: &str) {
    let deadline = Instant::now() + EVENT_BOUND;
    while count(root, message, flag) == 0 {
        assert!(
            Instant::now() < deadline,
            "no `{message}` event{} for the root within {EVENT_BOUND:?}: {meaning}. The root's \
             events, in order:\n{}",
            flag.map(|(n, v)| format!(" with {n}={v}"))
                .unwrap_or_default(),
            log_of(root)
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

// --- The environment -------------------------------------------------------------------------

/// Serializes the cases' use of [`CASE_VARS`].
static ENV_LOCK: Mutex<()> = Mutex::new(());

/// Holds [`ENV_LOCK`] with every one of [`CASE_VARS`] unset but those [`set`](Self::set), and
/// unsets them all again before it releases the lock, on a panic too.
struct EnvScope {
    /// The held lock, released after [`Drop::drop`] has unset the variables.
    _lock: MutexGuard<'static, ()>,
}

impl EnvScope {
    /// Takes [`ENV_LOCK`], recovering it from a panicked case, and unsets [`CASE_VARS`].
    fn take() -> Self {
        let lock = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        for var in CASE_VARS {
            std::env::remove_var(var);
        }
        Self { _lock: lock }
    }

    /// Sets `var`, one of [`CASE_VARS`], to `value`.
    fn set(&self, var: &str, value: &str) {
        assert!(CASE_VARS.contains(&var), "{var} is not one of CASE_VARS");
        std::env::set_var(var, value);
    }

    /// Holds each new watch back for `delay` and bounds a watched listing's wait for its watch
    /// at `wait`.
    fn watch(delay: Duration, wait: Duration) -> Self {
        let scope = Self::take();
        scope.set(DELAY_VAR, &delay.as_millis().to_string());
        scope.set(WAIT_VAR, &wait.as_millis().to_string());
        scope
    }
}

impl Drop for EnvScope {
    fn drop(&mut self) {
        for var in CASE_VARS {
            std::env::remove_var(var);
        }
    }
}

// --- Helpers ---------------------------------------------------------------------------------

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

/// Waits up to `bound` for `search` to reach `complete`, then returns whether it is `truncated`.
/// Panics with `meaning`, what a timeout means, and the root's events.
fn wait_complete(search: &FileSearch, root: &Path, bound: Duration, meaning: &str) -> bool {
    let deadline = Instant::now() + bound;
    loop {
        {
            let state = search.read();
            if state.complete {
                return state.truncated;
            }
        }
        assert!(
            Instant::now() < deadline,
            "the file search did not reach `complete` within {bound:?}: {meaning}. It lists {} \
             entries; the root's events, in order:\n{}",
            search.read().entries.len(),
            log_of(root)
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Polls `search` until it lists every one of `names`, for up to `bound`, and returns the
/// displays. Panics with `meaning`, what a timeout means, the displays and the root's events.
fn poll_listed(
    search: &FileSearch,
    root: &Path,
    names: &[&str],
    bound: Duration,
    meaning: &str,
) -> Result<BTreeSet<String>, String> {
    let deadline = Instant::now() + bound;
    loop {
        let seen = displays(search);
        if names.iter().all(|n| seen.contains(*n)) {
            return Ok(seen);
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "the search did not list {names:?} within {bound:?}: {meaning}. It lists {seen:?}; \
                 the root's events, in order:\n{}",
                log_of(root)
            ));
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Asserts that no `fs watch live` event of `root` was recorded yet, which a case that changes the
/// tree inside the gap needs.
fn assert_watch_not_live(root: &Path) {
    assert_eq!(
        count(root, "fs watch live", None),
        0,
        "premise: the root's watch went live before the listing was complete, so the case cannot \
         change the tree inside the gap; widen GAP_DELAY ({GAP_DELAY:?}). The root's events, in \
         order:\n{}",
        log_of(root)
    );
}

/// Ends `search`, then `core`.
fn finish<C: CoreApi>(core: C, search: FileSearch) {
    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}

// --- WG1 -------------------------------------------------------------------------------------

/// WG1's body: a walked root whose listing starts before its watch, and a file made once the
/// listing is complete and before the watch is live, which the catch-up lists.
fn walked_gap_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    record_events();
    let (_dir, root) = canonical_tempdir();
    write_text(&root.join("keep.md"), "k\n");

    let env = EnvScope::watch(GAP_DELAY, Duration::ZERO);
    let (core, _waiter) = start(root.clone());
    let search = core.start_file_search(no_wake());
    wait_complete(
        &search,
        &root,
        LISTING_TIMEOUT,
        "a listing that waits for no watch did not finish a tiny tree",
    );
    drop(env);

    let first = displays(&search);
    assert!(
        first.contains("keep.md") && !first.contains("gap.md"),
        "premise: the first listing holds keep.md and not gap.md, which the case has yet to \
         write; got {first:?}"
    );
    assert_watch_not_live(&root);

    write_text(&root.join("gap.md"), "g\n");
    wait_for_event(
        &root,
        "rescanning file search",
        Some(("catch_up", true)),
        "a listing that passed its gate before the watch went live got no catch-up re-list; a \
         `rescanning file search` with catch_up=false alone means a watcher event's re-list ran \
         in its place",
    );
    poll_listed(
        &search,
        &root,
        &["gap.md"],
        EVENT_BOUND,
        "the catch-up re-list started but did not list the file made in the gap",
    )
    .unwrap_or_else(|timeout| panic!("{timeout}"));

    std::thread::sleep(SETTLE);
    let catch_ups = count(&root, "rescanning file search", Some(("catch_up", true)));
    assert_eq!(
        catch_ups,
        1,
        "one watch went live on the root, so it owes the session one catch-up re-list; got \
         {catch_ups}. The root's events, in order:\n{}",
        log_of(&root)
    );

    finish(core, search);
}

#[test]
fn a_file_made_before_a_walked_roots_watch_is_listed() {
    walked_gap_case(start_core_at);
}

#[test]
fn a_file_made_before_a_walked_roots_watch_is_listed_through_server() {
    walked_gap_case(start_served_at);
}

// --- WG2 -------------------------------------------------------------------------------------

/// WG2's body: a git root whose listing starts before its watch, and an untracked file made once
/// the listing is complete and before the watch is live. macOS catches it up; Linux leaves it to
/// the next event, the accepted gap.
fn git_gap_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    record_events();
    let (_dir, root) = canonical_tempdir();
    git_in(&root, &["init", "-q", "-b", "main"]);
    write_text(&root.join(".gitignore"), "*.log\n");
    write_text(&root.join("keep.md"), "k\n");
    write_text(&root.join("tracked.log"), "t\n");
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["add", "-f", "tracked.log"]);
    git_in(&root, &["commit", "-q", "-m", "fixture"]);

    let env = EnvScope::watch(GAP_DELAY, Duration::ZERO);
    let (core, _waiter) = start(root.clone());
    let search = core.start_file_search(no_wake());
    wait_complete(
        &search,
        &root,
        LISTING_TIMEOUT,
        "a listing that waits for no watch did not finish a tiny repository",
    );
    drop(env);

    let first = displays(&search);
    assert!(
        first.contains("tracked.log") && first.contains("keep.md") && !first.contains("gap.md"),
        "premise: the first listing is a git listing, which lists the tracked tracked.log that a \
         walk drops as ignored, and holds keep.md and not gap.md; got {first:?}"
    );
    assert_watch_not_live(&root);

    write_text(&root.join("gap.md"), "g\n");
    wait_for_event(
        &root,
        "fs watch live",
        None,
        "the root's watch, held back by GAP_DELAY, never went live",
    );
    if cfg!(target_os = "macos") {
        git_gap_caught_up(&search, &root);
    } else {
        git_gap_left_to_the_next_event(&search, &root);
    }

    finish(core, search);
}

/// WG2 on macOS: the catch-up re-lists a git listing and lists `gap.md`.
fn git_gap_caught_up(search: &FileSearch, root: &Path) {
    wait_for_event(
        root,
        "rescanning file search",
        Some(("catch_up", true)),
        "on macOS a git listing that passed its gate before the watch went live got no catch-up \
         re-list; a `catch-up skipped` means the skip applied on macOS",
    );
    poll_listed(
        search,
        root,
        &["gap.md"],
        EVENT_BOUND,
        "the catch-up re-list started but did not list the untracked file made in the gap",
    )
    .unwrap_or_else(|timeout| panic!("{timeout}"));
    let skipped = count(root, "catch-up skipped", None);
    assert_eq!(
        skipped,
        0,
        "on macOS a git listing's catch-up lists again, so it is never skipped; got {skipped} \
         `catch-up skipped`. The root's events, in order:\n{}",
        log_of(root)
    );
}

/// WG2 off macOS: the catch-up of a git listing is skipped, `gap.md` stays unlisted, and the next
/// event lists it with the file that event names.
fn git_gap_left_to_the_next_event(search: &FileSearch, root: &Path) {
    wait_for_event(
        root,
        "catch-up skipped",
        None,
        "off macOS a git listing's catch-up was not skipped; a `rescanning file search` with \
         catch_up=true means it listed again",
    );
    std::thread::sleep(SETTLE);
    let relists = count(root, "rescanning file search", None);
    let listed = displays(search);
    assert!(
        relists == 0 && !listed.contains("gap.md"),
        "off macOS an untracked file made in a git root's gap waits for the next event, so \
         nothing re-lists the session; got {relists} `rescanning file search`, gap.md listed: {}. \
         With catch_up=false, P1 or P2 is false: the watcher reported the file made before its \
         watch, or the repository-state poll saw a stamp change. The root's events, in \
         order:\n{}",
        listed.contains("gap.md"),
        log_of(root)
    );

    write_text(&root.join("next.md"), "n\n");
    poll_listed(
        search,
        root,
        &["gap.md", "next.md"],
        EVENT_BOUND,
        "a file created under the live watch did not re-list the session, which would list the \
         gap's file with it",
    )
    .unwrap_or_else(|timeout| panic!("{timeout}"));
}

#[test]
fn a_file_made_before_a_git_roots_watch() {
    git_gap_case(start_core_at);
}

#[test]
fn a_file_made_before_a_git_roots_watch_through_server() {
    git_gap_case(start_served_at);
}

// --- WG3 -------------------------------------------------------------------------------------

/// WG3's body: a listing that waits for its root's watch, held back for less than the wait, lists
/// after the watch is live and never again.
fn waits_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    record_events();
    let (_dir, root) = canonical_tempdir();
    write_text(&root.join("keep.md"), "k\n");

    let env = EnvScope::watch(WAIT_DELAY, LONG_WAIT);
    let (core, _waiter) = start(root.clone());
    let search = core.start_file_search(no_wake());
    wait_complete(
        &search,
        &root,
        EVENT_BOUND,
        "the listing waited past its watch going live, as for a gate nothing opened",
    );
    drop(env);

    let logged = logged_for(&root);
    let live = logged.iter().position(|l| l.message == "fs watch live");
    let walking = logged
        .iter()
        .position(|l| l.message == "spawn_traversal walking");
    let ahead = walking.and_then(|i| logged[i].flag("ahead_of_watch"));
    assert!(
        matches!((live, walking), (Some(l), Some(w)) if l < w) && ahead == Some(false),
        "a listing that waits for its watch starts walking after the watch is live, not ahead \
         of it; got `fs watch live` at {live:?} and `spawn_traversal walking` at {walking:?} \
         with ahead_of_watch={ahead:?}. The root's events, in order:\n{}",
        log_of(&root)
    );

    std::thread::sleep(SETTLE);
    let relists = count(&root, "rescanning file search", None);
    let skipped = count(&root, "catch-up skipped", None);
    assert!(
        relists == 0 && skipped == 0,
        "a listing that started under a live watch of an unchanged tree lists once and owes no \
         catch-up; got {relists} `rescanning file search` and {skipped} `catch-up skipped`. The \
         root's events, in order:\n{}",
        log_of(&root)
    );

    finish(core, search);
}

#[test]
fn a_listing_that_waits_for_its_watch_lists_once() {
    waits_case(start_core_at);
}

#[test]
fn a_listing_that_waits_for_its_watch_lists_once_through_server() {
    waits_case(start_served_at);
}

// --- WG4 -------------------------------------------------------------------------------------

/// WG4: a search with the watcher off has no watch to wait for, so its listing starts at once
/// whatever the wait. In process only: `WOLF_FS_WATCH` is read as a search starts, which a
/// served search does on its server's thread.
#[test]
fn an_unwatched_listing_does_not_wait() {
    record_events();
    let (_dir, root) = canonical_tempdir();
    write_text(&root.join("keep.md"), "k\n");

    let env = EnvScope::watch(Duration::ZERO, LONG_WAIT);
    let (core, _waiter) = start_core_at(root.clone());
    env.set("WOLF_FS_WATCH", "0");
    let search = core.start_file_search(no_wake());
    wait_complete(
        &search,
        &root,
        LISTING_TIMEOUT,
        "an unwatched listing waited for a watch it will never get",
    );
    drop(env);

    std::thread::sleep(SETTLE);
    let ahead: Vec<Option<bool>> = logged_for(&root)
        .iter()
        .filter(|l| l.message == "spawn_traversal walking")
        .map(|l| l.flag("ahead_of_watch"))
        .collect();
    let live = count(&root, "fs watch live", None);
    assert!(
        ahead == [Some(false)] && live == 0,
        "an unwatched listing passes an open gate and adds no watch; got ahead_of_watch {ahead:?} \
         over the root's `spawn_traversal walking` events and {live} `fs watch live`. The root's \
         events, in order:\n{}",
        log_of(&root)
    );

    finish(core, search);
}

// --- WG5 -------------------------------------------------------------------------------------

/// WG5: a truncated walk's catch-up lists nothing, as a re-walk would stop at the same cap. In
/// process only: `WOLF_SEARCH_MAX_ENTRIES` is read as a search starts, which a served search
/// does on its server's thread.
#[test]
fn a_truncated_walks_catch_up_lists_nothing() {
    record_events();
    let (_dir, root) = canonical_tempdir();
    for n in 0..5 {
        write_text(&root.join(format!("f{n}.md")), "f\n");
    }

    let env = EnvScope::watch(GAP_DELAY, Duration::ZERO);
    let (core, _waiter) = start_core_at(root.clone());
    env.set("WOLF_SEARCH_MAX_ENTRIES", "2");
    let search = core.start_file_search(no_wake());
    let truncated = wait_complete(
        &search,
        &root,
        LISTING_TIMEOUT,
        "a listing that waits for no watch did not finish a tiny tree",
    );
    drop(env);
    assert!(
        truncated,
        "premise: five files under a cap of two end truncated; the search lists {:?}",
        displays(&search)
    );
    assert_watch_not_live(&root);

    write_text(&root.join("gap.md"), "g\n");
    wait_for_event(
        &root,
        "fs watch live",
        None,
        "the root's watch, held back by GAP_DELAY, never went live",
    );
    wait_for_event(
        &root,
        "catch-up skipped",
        None,
        "a truncated walk's catch-up was not skipped; a `rescanning file search` with \
         catch_up=true means it walked again",
    );
    std::thread::sleep(SETTLE);
    let relists = count(&root, "rescanning file search", None);
    assert_eq!(
        relists,
        0,
        "a truncated walk's skipped catch-up re-walks nothing, and a create under its watch is no \
         forced event; got {relists} `rescanning file search`. The root's events, in order:\n{}",
        log_of(&root)
    );

    finish(core, search);
}

// --- WG6 -------------------------------------------------------------------------------------

/// The kernel's bound on one inotify instance's queue of events.
#[cfg(target_os = "linux")]
const MAX_QUEUED_EVENTS: &str = "/proc/sys/fs/inotify/max_queued_events";

/// The most directories WG6 makes: a [`MAX_QUEUED_EVENTS`] above it fails as a premise rather than
/// make that many.
#[cfg(target_os = "linux")]
const QUEUE_CEILING: usize = 262_144;

/// [`MAX_QUEUED_EVENTS`] as a count. Panics, as a premise, when it does not read or parse, or
/// passes [`QUEUE_CEILING`].
#[cfg(target_os = "linux")]
fn max_queued_events() -> usize {
    let text = fs::read_to_string(MAX_QUEUED_EVENTS)
        .unwrap_or_else(|e| panic!("premise: could not read {MAX_QUEUED_EVENTS}: {e}"));
    let limit: usize = text.trim().parse().unwrap_or_else(|e| {
        panic!("premise: {MAX_QUEUED_EVENTS} holds {text:?}, not a count of events: {e}")
    });
    assert!(
        (1..=QUEUE_CEILING).contains(&limit),
        "premise: fs.inotify.max_queued_events is {limit}, outside 1..={QUEUE_CEILING}; WG6 makes \
         that many directories to overflow the queue, and will not make more than {QUEUE_CEILING}"
    );
    limit
}

/// Makes `root` a git root whose `.gitignore` holds `gen/`, with `keep.md` committed.
#[cfg(target_os = "linux")]
fn git_root_ignoring_gen(root: &Path) {
    git_in(root, &["init", "-q", "-b", "main"]);
    write_text(&root.join(".gitignore"), "gen/\n");
    write_text(&root.join("keep.md"), "k\n");
    git_in(root, &["add", "-A"]);
    git_in(root, &["commit", "-q", "-m", "fixture"]);
}

/// The value of the `bool` field `flag` over every `message` event of `root`, in order.
#[cfg(target_os = "linux")]
fn flags_of(root: &Path, message: &str, flag: &str) -> Vec<Option<bool>> {
    logged_for(root)
        .iter()
        .filter(|l| l.message == message)
        .map(|l| l.flag(flag))
        .collect()
}

/// WG6: a search of root A, then of root B, whose recursive watch's add overflows the inotify
/// queue A's watch shares. B's catch-up stands for that overflow, so B lists once, while A, whose
/// watch may have lost events and which B's watch owed no catch-up, re-lists. In process only:
/// a served search reaches the same watcher thread.
#[cfg(target_os = "linux")]
#[test]
fn a_new_watchs_own_overflow_relists_only_other_sessions() {
    record_events();
    let dirs = max_queued_events();
    let (_dir_a, root_a) = canonical_tempdir();
    git_root_ignoring_gen(&root_a);
    let (_dir_b, root_b) = canonical_tempdir();
    git_root_ignoring_gen(&root_b);
    for n in 0..dirs {
        let dir = root_b.join("gen").join(format!("d{n}"));
        fs::create_dir_all(&dir)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
    }
    let path_b = root_b
        .to_str()
        .filter(|p| p.is_ascii() && !p.contains(' '))
        .unwrap_or_else(|| {
            panic!(
                "premise: `:cd` types B's path, which must be ASCII without spaces; got {}",
                root_b.display()
            )
        })
        .to_owned();

    let env = EnvScope::take();
    let (core, waiter) = start_core_at(root_a.clone());
    let search_a = core.start_file_search(no_wake());
    wait_complete(
        &search_a,
        &root_a,
        LISTING_TIMEOUT,
        "A's listing of a tiny repository did not finish",
    );
    wait_for_event(&root_a, "fs watch live", None, "A's watch never went live");
    std::thread::sleep(SETTLE);
    let relists_a = count(&root_a, "rescanning file search", None);
    assert_eq!(
        relists_a,
        0,
        "premise: A, a git listing of an unchanged repository, lists once before B's watch exists, \
         as its catch-up is skipped or not owed; got {relists_a} `rescanning file search`. A's \
         events, in order:\n{}",
        log_of(&root_a)
    );

    waiter.wait_for_flush(&core, common::FLUSH_TIMEOUT, || {
        common::ex_command(&core, &format!("cd {path_b}"));
    });
    common::poll_until(
        &waiter,
        "live_cwd() to follow the :cd into B before its search",
        || core.live_cwd().as_deref() == Some(root_b.as_path()),
        |&ok| ok,
    );
    let search_b = core.start_file_search(no_wake());
    wait_complete(
        &search_b,
        &root_b,
        LISTING_TIMEOUT,
        "B's listing of a tiny repository, whose gen/ it ignores, did not finish",
    );
    drop(env);

    let ahead = flags_of(&root_b, "spawn_traversal walking", "ahead_of_watch");
    assert!(
        ahead == [Some(true)],
        "premise P6: B's listing passes its gate before B's watch goes live, so that watch's pass \
         owes it a catch-up; got ahead_of_watch {ahead:?} over B's `spawn_traversal walking` \
         events. B's events, in order:\n{}",
        log_of(&root_b)
    );
    wait_for_event(&root_b, "fs watch live", None, "B's watch never went live");
    wait_for_event(
        &root_b,
        "catch-up skipped",
        None,
        "B's git listing, which started ahead of its watch, got no skipped catch-up; a \
         `rescanning file search` with catch_up=true means its catch-up listed again",
    );
    wait_for_event(
        &root_b,
        "fs watch overflow",
        None,
        "premise P5: either the add of B's watch over max_queued_events directories did not \
         overflow the inotify queue, or core logs no `fs watch overflow` for an overflow",
    );

    wait_for_event(
        &root_a,
        "rescanning file search",
        Some(("catch_up", false)),
        "the overflow B's add caused did not re-list A, whose watch shares the queue and which \
         B's watch owed no catch-up",
    );

    std::thread::sleep(SETTLE);
    let relists_b = count(&root_b, "rescanning file search", None);
    let own_b = flags_of(&root_b, "fs watch overflow", "own");
    assert!(
        relists_b == 0 && own_b == [Some(true)],
        "B's catch-up, skipped for its git listing, stands for the overflow its own watch's add \
         caused, so B lists once and its overflow is its own; got {relists_b} `rescanning file \
         search` for B and own {own_b:?} over B's `fs watch overflow` events. B's events, in \
         order:\n{}\nA's events, in order:\n{}",
        log_of(&root_b),
        log_of(&root_a)
    );

    drop(search_a);
    finish(core, search_b);
}

// --- WG7 -------------------------------------------------------------------------------------

/// WG7's body: a git root whose watch is held back past the case's end, and a `git add` of an
/// ignored file once the first listing is complete. Only the repository-state poll can surface
/// it, as the change lies under `.git/` and the watch is not live, so the re-list shows that the
/// poll does not wait for the watcher thread's watch step.
fn held_watch_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    record_events();
    let (_dir, root) = canonical_tempdir();
    git_in(&root, &["init", "-q", "-b", "main"]);
    write_text(&root.join(".gitignore"), "*.log\n");
    write_text(&root.join("keep.md"), "k\n");
    write_text(&root.join("tracked.log"), "t\n");
    git_in(&root, &["add", "-A"]);
    git_in(&root, &["add", "-f", "tracked.log"]);
    git_in(&root, &["commit", "-q", "-m", "fixture"]);
    write_text(&root.join("new.log"), "n\n");

    let env = EnvScope::watch(HELD_DELAY, Duration::ZERO);
    let (core, _waiter) = start(root.clone());
    let search = core.start_file_search(no_wake());
    wait_complete(
        &search,
        &root,
        LISTING_TIMEOUT,
        "a listing that waits for no watch did not finish a tiny repository",
    );
    drop(env);

    let first = displays(&search);
    assert!(
        first.contains("tracked.log") && first.contains("keep.md") && !first.contains("new.log"),
        "premise: the first listing is a git listing, which lists the tracked tracked.log that a \
         walk drops as ignored, and holds keep.md and not the untracked, ignored new.log; got \
         {first:?}"
    );

    git_in(&root, &["add", "-f", "new.log"]);
    poll_listed(
        &search,
        &root,
        &["new.log"],
        EVENT_BOUND,
        "no re-list came after `git add -f new.log` while the watcher thread was held in its \
         watch step, so the repository-state poll waits on that thread",
    )
    .unwrap_or_else(|timeout| panic!("{timeout}"));

    let live = count(&root, "fs watch live", None);
    let forced = count(&root, "rescanning file search", Some(("catch_up", false)));
    assert!(
        live == 0 && forced >= 1,
        "new.log is listed, so this checks it came from a forced re-list while the watch was \
         still held: got {live} `fs watch live` (above 0 means HELD_DELAY ran out, and the case \
         proves nothing) and {forced} `rescanning file search` with catch_up=false (0 means \
         something other than a forced re-list listed it). The root's events, in order:\n{}",
        log_of(&root)
    );

    finish(core, search);
}

#[test]
fn a_git_add_relists_while_the_watch_is_held_back() {
    held_watch_case(start_core_at);
}

#[test]
fn a_git_add_relists_while_the_watch_is_held_back_through_server() {
    held_watch_case(start_served_at);
}

//! The async, streaming file-list traversal and its [`FileSearch`] session.
//!
//! A [`FileSearch`] is the picker's view of "all the files under the search
//! root". It is created by [`crate::api::WolfCore::start_file_search`], which
//! synchronously seeds the most-recently-used files (so a reader sees them
//! immediately) and then spawns a background listing that streams the rest in.
//!
//! ## Shape (mirrors the render-state snapshot)
//!
//! The collected results live in a [`FileSearchState`] behind a single
//! [`parking_lot::RwLock`]. The traversal task takes the *write* lock only to
//! merge a finished batch into the entries (and bump [`FileSearchState::version`] and swap in
//! [`FileSearchState::tree`]), never holding it across IO or the wake callback.
//! Readers take an *owned* read guard via [`FileSearch::read`] (owning an `Arc`
//! clone of the lock), so the guard's lifetime is independent of the
//! [`FileSearch`].
//!
//! ## Traversal rules
//!
//! What a listing holds is `specs/project-files.md`'s. In a git working tree it
//! takes the git rule, which `git_listing.rs` reads with `gix`: no cap, and never
//! `truncated`. Elsewhere, or when the repository cannot be read, it takes the
//! walk rule.
//!
//! The walk uses the `ignore` crate (ripgrep's walker) under [`PROJECT_IGNORE`],
//! the walk's rules, which content search's `rg` shares outside a git working
//! tree. It honors `.gitignore` inside a repository and outside one alike, in the
//! root and in every ancestor up to `/`, along with the global git ignore and each
//! directory's `.git/info/exclude`; it reads no `.ignore` file, shows dotfiles
//! (only those rules filter), does not follow symlinks (so symlink loops cannot
//! hang it), and is bounded by [`SearchBounds`].
//!
//! Both rules never list anything under [`EXCLUDED_DIR_NAMES`] (`.git/` and our
//! own `.wolf/` cache), which content search excludes too. Each candidate is
//! classified by [`listable_len`]: plain files are kept, a symlink is kept
//! only when its target is a plain file, and directories / broken or directory
//! symlinks are dropped.
//!
//! ## The filesystem watcher
//!
//! [`SearchRegistry`] runs a `notify` watcher on its own `wolf-fs-watch`
//! thread. It watches the root of every live session started with the watcher
//! on, judges each event's paths by the walk's own rules ([`WatchFilter`]), and
//! forwards the survivors to [`SearchRegistry::notify_fs_changed`], so a change
//! made outside Neovim reaches the sessions with no nvim event at all.
//!
//! Under `WOLF_FS_WATCH_FED=1` the thread makes no `notify` watcher: a watch goes
//! live at once, and its only events are those [`SearchRegistry::feed`] hands it,
//! so a test drives the watcher's rules without waiting on a backend's delivery.
//!
//! The registry's own `wolf-repo-poll` thread polls, every [`REPO_STATE_POLL`],
//! the repository-state files each watched session's git listing recorded
//! ([`FileSearchState::repo_stamps`]), and forwards a changed one as a forced
//! event. A checkout, a `git add` or an exclude edit changes only files under
//! `.git/`, whose events the watcher drops.
//!
//! A watched session's first listing passes a [`WatchGate`] first, which holds it until the
//! watch on its root is live, for at most the registry's wait ([`FS_WATCH_WAIT_DEFAULT`]). A
//! listing that starts before the watch is live gets a catch-up once it is: [`rescan_session`]
//! lists it again, unless [`catch_up_skipped`] says the gap needs no listing. Off macOS, the
//! inotify queue overflow that a new watch's own add causes is left to that catch-up
//! ([`Watching::on_overflow`]).

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::{ArcRwLockReadGuard, Condvar, Mutex, RawRwLock, RwLock};
use serde::{Deserialize, Serialize};

use crate::git_listing::{self, FileStamp};
use crate::mru::MruStore;
use crate::rank::MruRanks;
use crate::shared::WakeFn;
use crate::tree::TreeIndex;

/// How long the streaming traversal buffers what it finds before it publishes
/// it (a version bump, a tree index and a wake). Overridable via
/// `WOLF_SEARCH_FLUSH_MS`.
const TRAVERSAL_FLUSH_DEFAULT: Duration = Duration::from_millis(100);

/// The directory names nothing is listed under: the walk prunes them, the git rule
/// drops a file under one even when git tracks it, and content search's `rg`
/// exclusion globs in `search.rs` take them too, so the three cannot drift.
pub(crate) const EXCLUDED_DIR_NAMES: [&str; 2] = [".git", ".wolf"];

/// The ignore-file rules of the walk rule. [`walk_files`] builds its walker from
/// them, and content search passes [`IgnoreRules::rg_args`] to the `rg` that walks
/// a root outside a git working tree, where the picker and the search then agree on
/// the ignore files. In a git working tree the search reads the list itself
/// (`specs/project-files.md#6-content-search`).
pub(crate) struct IgnoreRules {
    /// Skip dotfiles (`ignore`'s `hidden`).
    pub(crate) hidden: bool,
    /// Read `.ignore` files (`ignore`'s `ignore`). `rg` reads `.rgignore` under
    /// the same switch.
    pub(crate) dot_ignore: bool,
    /// Read `.gitignore` only inside a git repository.
    pub(crate) require_git: bool,
}

/// The rules the walk follows, and content search's walk.
pub(crate) const PROJECT_IGNORE: IgnoreRules = IgnoreRules {
    hidden: false,
    dot_ignore: false,
    require_git: false,
};

impl IgnoreRules {
    /// The `rg` flags that give these rules over `rg`'s defaults, which already
    /// read the gitignore files, the global excludes, `info/exclude` and the
    /// parents' rules, as the walk does.
    pub(crate) fn rg_args(&self) -> Vec<&'static str> {
        let mut args = Vec::new();
        if !self.hidden {
            args.push("--hidden");
        }
        if !self.dot_ignore {
            args.push("--no-ignore-dot");
        }
        if !self.require_git {
            args.push("--no-require-git");
        }
        args
    }
}

/// Default cap on the number of listable files a single traversal will stream
/// before it stops early (marking the result [`FileSearchState::truncated`]).
/// Generous enough not to hurt real projects; overridable via
/// `WOLF_SEARCH_MAX_ENTRIES`.
const SEARCH_MAX_ENTRIES_DEFAULT: usize = 50_000;

/// Default wall-clock budget for a single traversal. Once elapsed the walk stops
/// early (marking the result [`FileSearchState::truncated`]). Overridable via
/// `WOLF_SEARCH_BUDGET_MS`.
const SEARCH_BUDGET_DEFAULT: Duration = Duration::from_secs(5);

/// Default maximum directory depth for a single traversal (`ignore`'s
/// convention: the root is depth 0, so a file directly in the root is depth 1).
/// Overridable via `WOLF_SEARCH_MAX_DEPTH`. Depth pruning is SILENT (invisible in
/// the `ignore` API), so it does NOT set [`FileSearchState::truncated`].
const SEARCH_MAX_DEPTH_DEFAULT: usize = 64;

/// Default debounce for the fs-event-driven rescan (see [`SearchRegistry`]): a
/// burst of `wolf_fs_changed` notifications coalesces into one rescan decision,
/// made once the burst has gone this long without an event. Overridable via
/// `WOLF_RESCAN_DEBOUNCE_MS`.
const RESCAN_DEBOUNCE_DEFAULT: Duration = Duration::from_millis(200);

/// How many debounce windows a burst that never goes quiet waits, from its
/// first event, before its rescan decision is made anyway. Public for
/// `tests/file_search_publish.rs`, which sizes its windows by it.
pub const RESCAN_MAX_WAIT_WINDOWS: u32 = 10;

/// Whether a new search's session is watched by the filesystem watcher:
/// `WOLF_FS_WATCH` trimmed equal to `0` turns it off, and anything else, unset
/// included, leaves it on. Read once per search on the calling thread, like
/// [`SearchBounds::from_env`]. Off, the session sees an external change only
/// through an nvim `wolf_fs_changed` trigger.
pub(crate) fn fs_watch_from_env() -> bool {
    !matches!(std::env::var("WOLF_FS_WATCH"), Ok(v) if v.trim() == "0")
}

/// Poll cadence while a rescan waits for a session's INITIAL traversal to
/// finish (a swap must never race [`append_batch`]). The wait has no deadline,
/// since a git listing has no budget; a cancel ends it.
const RESCAN_COMPLETE_POLL: Duration = Duration::from_millis(25);

/// How often the `wolf-repo-poll` thread stamps the repository-state files of the watched
/// sessions' git listings ([`FileSearchState::repo_stamps`]), while a live session has `watch`
/// set.
const REPO_STATE_POLL: Duration = Duration::from_millis(500);

/// How long after a reconcile pass made a watch live an overflow the watcher's callback gets is
/// still taken for that watch's own ([`own_overflow`]). notify reports the overflow its own
/// recursive add causes as soon as the add returns; the grace bounds how late an unrelated
/// overflow can be taken for it.
const OWN_OVERFLOW_GRACE: Duration = Duration::from_secs(1);

/// How long a watched session's first listing waits for the watch on its root to go live, unless
/// `WOLF_FS_WATCH_WAIT_MS` trims and parses to a count of milliseconds, zero included, when the
/// registry is made. macOS waits, as an FSEvents stream starts without reading the tree; a
/// recursive inotify watch walks the whole tree first, so Linux lists at once and catches up
/// (notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap).
#[cfg(target_os = "macos")]
const FS_WATCH_WAIT_DEFAULT: Duration = Duration::from_millis(250);

/// How long a watched session's first listing waits for its root's watch: not at all, off macOS.
/// See the macOS constant.
#[cfg(not(target_os = "macos"))]
const FS_WATCH_WAIT_DEFAULT: Duration = Duration::ZERO;

/// The milliseconds `var` trims and parses to, zero included, or `None` when it is unset or
/// does not parse.
fn millis_from_env(var: &str) -> Option<Duration> {
    std::env::var(var)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_millis)
}

/// The bounds that keep a single file-search walk from running away (e.g. a
/// fallback walk of the entire `$HOME` tree): an entry cap, a wall-clock budget,
/// a max depth, and a set of absolute directories to skip outright; plus the
/// streaming traversal's publish interval. A git listing takes only the publish
/// interval: the caps are the walk's.
///
/// Resolved once (synchronously, on the calling thread) per search via
/// [`SearchBounds::from_env`] and moved into the traversal closure. `skip_dirs`
/// starts empty; the caller populates it with pathological trees (e.g.
/// `~/Library`, `~/.cache`) that should never be walked.
///
/// `Clone` because a long-lived session's [`SessionEntry`] keeps its own copy
/// (a rescan that walks does so under the SAME caps as the initial traversal).
#[derive(Clone)]
pub(crate) struct SearchBounds {
    /// Stop streaming after this many listable files (then set `truncated`).
    pub(crate) max_entries: usize,
    /// Stop the walk once this much wall-clock time has elapsed (then set
    /// `truncated`).
    pub(crate) budget: Duration,
    /// Maximum directory depth (`ignore`'s root=depth-0 convention).
    pub(crate) max_depth: usize,
    /// Absolute directories to prune outright (never descended into).
    pub(crate) skip_dirs: HashSet<PathBuf>,
    /// How often the streaming traversal publishes what it has found. The
    /// rescan, which swaps once, does not read it.
    pub(crate) flush: Duration,
}

impl SearchBounds {
    /// Reads the caps from the environment, falling back to the defaults on any
    /// unset / unparsable / zero value (the `> 0` guard avoids a zero cap or a
    /// `Duration::ZERO` instant-truncation). Mirrors the `WOLF_RPC_TIMEOUT_MS`
    /// guard pattern in `api.rs`. `skip_dirs` starts empty (caller populates).
    pub(crate) fn from_env() -> Self {
        let max_entries = std::env::var("WOLF_SEARCH_MAX_ENTRIES")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(SEARCH_MAX_ENTRIES_DEFAULT);
        let budget = std::env::var("WOLF_SEARCH_BUDGET_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&ms| ms > 0)
            .map(Duration::from_millis)
            .unwrap_or(SEARCH_BUDGET_DEFAULT);
        let max_depth = std::env::var("WOLF_SEARCH_MAX_DEPTH")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(SEARCH_MAX_DEPTH_DEFAULT);
        let flush = std::env::var("WOLF_SEARCH_FLUSH_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&ms| ms > 0)
            .map(Duration::from_millis)
            .unwrap_or(TRAVERSAL_FLUSH_DEFAULT);
        Self {
            max_entries,
            budget,
            max_depth,
            skip_dirs: HashSet::new(),
            flush,
        }
    }
}

/// A file known to the picker: an absolute `path` (used to open the file) and a
/// `display` string (the path relative to the search root, what the UI shows and
/// ranks). Its recently-opened rank, if any, lies beside it, in
/// [`FileSearchState::ranks`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Absolute path to the file (used to issue `InputEvent::Open`).
    pub path: PathBuf,
    /// Path relative to the search root (the cwd), what the UI shows and ranks.
    pub display: String,
}

/// The order of a file search's entries: by the bytes of `display`, then by those of `path` for
/// two entries that display alike
/// (`specs/project-files.md#5-one-list-for-the-picker-and-the-sidebar`).
#[must_use]
pub fn entry_order(a: &FileEntry, b: &FileEntry) -> std::cmp::Ordering {
    a.display
        .cmp(&b.display)
        .then_with(|| a.path.as_os_str().cmp(b.path.as_os_str()))
}

/// One change to a file search's list, whose entries keep [`entry_order`]: the entries it
/// removes, by position, and those it adds, each placed by that order. A session server sends a
/// search's changes and its client applies them in order (`specs/sessions.md#searches`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListChange {
    /// The positions, in the list before the change, of the entries it removes, ascending.
    pub removed: Vec<usize>,
    /// The entries it adds, in [`entry_order`].
    pub added: Vec<FileEntry>,
}

impl ListChange {
    /// Whether the change removes and adds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty()
    }

    /// The change that makes `old` into `new`, both in [`entry_order`]: the position in `old` of
    /// each entry `new` lacks, and a clone of each entry `old` lacks.
    pub(crate) fn between(old: &[FileEntry], new: &[FileEntry]) -> ListChange {
        let mut change = ListChange::default();
        let (mut i, mut j) = (0, 0);
        while i < old.len() && j < new.len() {
            match entry_order(&old[i], &new[j]) {
                std::cmp::Ordering::Less => {
                    change.removed.push(i);
                    i += 1;
                }
                std::cmp::Ordering::Greater => {
                    change.added.push(new[j].clone());
                    j += 1;
                }
                std::cmp::Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
            }
        }
        change.removed.extend(i..old.len());
        change.added.extend_from_slice(&new[j..]);
        change
    }

    /// Applies the change to `entries`, which are in [`entry_order`]: removes the entries at
    /// `removed`, then merges in `added`, which is in that order too, placing each added entry by
    /// it and moving entries, cloning none. `false`, with `entries` untouched, when `removed` is
    /// not strictly ascending or names a position past the end.
    pub(crate) fn apply(self, entries: &mut Vec<FileEntry>) -> bool {
        let ListChange { removed, mut added } = self;
        let ascending = removed.windows(2).all(|pair| pair[0] < pair[1]);
        if !ascending || removed.last().is_some_and(|&last| last >= entries.len()) {
            return false;
        }
        if !removed.is_empty() {
            let mut next = removed.iter().peekable();
            let mut position = 0;
            entries.retain(|_| {
                let keep = next.peek() != Some(&&position);
                if !keep {
                    next.next();
                }
                position += 1;
                keep
            });
        }
        let appends = match (entries.last(), added.first()) {
            (Some(last), Some(first)) => entry_order(last, first).is_lt(),
            _ => true,
        };
        if appends {
            entries.append(&mut added);
            return true;
        }
        let kept = std::mem::take(entries);
        entries.reserve(kept.len() + added.len());
        let mut kept = kept.into_iter().peekable();
        let mut added = added.into_iter().peekable();
        loop {
            let take_kept = match (kept.peek(), added.peek()) {
                (Some(a), Some(b)) => entry_order(a, b).is_le(),
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            let next = if take_kept { kept.next() } else { added.next() };
            entries.extend(next);
        }
        true
    }
}

/// The collected state of a [`FileSearch`]: the entries found so far, whether the
/// traversal has finished, and a monotonic `version` bumped on every change.
///
/// `seen` is the dedup set of absolute paths already emitted (seeded with the MRU
/// paths so a rediscovered MRU file is not listed twice); it is internal.
pub struct FileSearchState {
    /// All entries collected so far, the MRU seed among them, in [`entry_order`] at every
    /// version.
    pub entries: Vec<FileEntry>,
    /// The recently-opened entries' ranks, by index into `entries`, rank 0 the
    /// most recent.
    pub ranks: MruRanks,
    /// `true` once the background traversal has finished (or will never run).
    pub complete: bool,
    /// `true` when the walk stopped early at the entry cap or the time budget —
    /// the result is complete but not exhaustive (more files exist under the root
    /// than were streamed). Depth pruning does NOT set this (it is invisible in
    /// the `ignore` API), so it reflects the entry-cap + time-budget caps only.
    /// Only a walk sets it: a git listing has no cap.
    pub truncated: bool,
    /// Monotonic version, bumped on each publish so readers can detect changes.
    pub version: u64,
    /// The tree index of `entries`, kept on the listing's thread and published with each
    /// `version`, so a tree view never builds one. Each version shares the directories a change
    /// left untouched with the one before, and does not change once published.
    pub tree: Arc<TreeIndex>,
    /// Each repository-state file the last complete git listing read, with its stamp from
    /// before the read; empty for a walk. The watcher re-lists the session when one differs.
    pub(crate) repo_stamps: Vec<(PathBuf, Option<FileStamp>)>,
    /// Absolute paths already emitted, for dedup across the MRU seed + traversal.
    seen: HashSet<PathBuf>,
    /// The last MRU seed, most recent first, which `ranks` ranks.
    recent: Vec<FileEntry>,
    /// The changes published since a session server last took them, `None` unless
    /// [`FileSearch::log_changes`] started the log. Never holds an empty change.
    log: Option<Vec<ListChange>>,
}

impl FileSearchState {
    /// Builds the initial state from the synchronous MRU `seed`, most recent
    /// first, deriving the dedup set from the seeded entries' paths and keeping
    /// the entries in [`entry_order`]. Starts at `version = 1`, `complete = false`.
    pub(crate) fn seeded(seed: Vec<FileEntry>) -> Self {
        let seen = seed.iter().map(|e| e.path.clone()).collect();
        let mut entries = seed.clone();
        entries.sort_by(entry_order);
        let tree = Arc::new(TreeIndex::build(&entries));
        let ranks = ranks_in(&entries, &seed);
        Self {
            entries,
            ranks,
            complete: false,
            truncated: false,
            version: 1,
            tree,
            repo_stamps: Vec::new(),
            seen,
            recent: seed,
            log: None,
        }
    }
}

/// What [`FileSearch::take_changes`] took, under one write lock.
pub(crate) struct TakenChanges {
    /// The changes logged since the last take, in order.
    pub(crate) changes: Vec<ListChange>,
    /// [`FileSearchState::complete`].
    pub(crate) complete: bool,
    /// [`FileSearchState::truncated`].
    pub(crate) truncated: bool,
    /// [`FileSearchState::ranks`].
    pub(crate) ranks: MruRanks,
}

/// An owned read guard over a [`FileSearchState`].
///
/// Owns an `Arc` clone of the lock (so its lifetime is independent of the
/// [`FileSearch`]); `Deref`s to [`FileSearchState`] so callers read
/// `guard.entries`, `guard.complete`, `guard.truncated`, `guard.version` and
/// `guard.tree` directly.
pub struct FileSearchReadGuard {
    guard: ArcRwLockReadGuard<RawRwLock, FileSearchState>,
}

impl std::ops::Deref for FileSearchReadGuard {
    type Target = FileSearchState;

    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

/// A live file-search session: the shared result state plus a cancel flag.
///
/// Dropping a [`FileSearch`] cancels its background traversal (so closing the
/// picker, or starting a new search, stops the old listing promptly).
pub struct FileSearch {
    state: Arc<RwLock<FileSearchState>>,
    cancel: Arc<AtomicBool>,
    end: EndHook,
}

/// What a search handle runs once, on its first cancel or its drop: a session
/// client's search ends its server's with it.
#[derive(Default)]
pub(crate) struct EndHook {
    /// The hook, `None` for a search with none.
    hook: Option<Box<dyn Fn() + Send + Sync>>,
    /// Whether it has run: a swap of its own, since a walk shares the cancel flag.
    ran: AtomicBool,
}

impl EndHook {
    /// A hook that runs `hook`.
    pub(crate) fn new(hook: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            hook: Some(Box::new(hook)),
            ran: AtomicBool::new(false),
        }
    }

    /// Runs the hook unless it has run.
    pub(crate) fn run(&self) {
        if let Some(hook) = &self.hook {
            if !self.ran.swap(true, Ordering::SeqCst) {
                hook();
            }
        }
    }
}

impl FileSearch {
    /// Assembles a [`FileSearch`] from its shared state and cancel flag (the
    /// traversal having already been spawned against the same handles).
    pub(crate) fn from_parts(state: Arc<RwLock<FileSearchState>>, cancel: Arc<AtomicBool>) -> Self {
        Self::with_end(state, cancel, EndHook::default())
    }

    /// [`from_parts`](Self::from_parts) with `end`, run on the first cancel or the drop.
    pub(crate) fn with_end(
        state: Arc<RwLock<FileSearchState>>,
        cancel: Arc<AtomicBool>,
        end: EndHook,
    ) -> Self {
        Self { state, cancel, end }
    }

    /// Reads the current search state (entries / complete / version).
    #[must_use]
    pub fn read(&self) -> FileSearchReadGuard {
        FileSearchReadGuard {
            guard: self.state.read_arc(),
        }
    }

    /// Starts the log of the changes each publish makes, seeded with a change that adds every
    /// entry present now. A session server starts it, and [`take_changes`](Self::take_changes)
    /// drains it; a search nothing drains keeps none.
    pub(crate) fn log_changes(&self) {
        let mut guard = self.state.write();
        let present = ListChange {
            removed: Vec::new(),
            added: guard.entries.clone(),
        };
        guard.log = Some(if present.is_empty() {
            Vec::new()
        } else {
            vec![present]
        });
    }

    /// Takes the changes logged since the last take, with `complete`, `truncated` and the
    /// ranks as of the last of them.
    pub(crate) fn take_changes(&self) -> TakenChanges {
        let mut guard = self.state.write();
        TakenChanges {
            changes: guard.log.as_mut().map(std::mem::take).unwrap_or_default(),
            complete: guard.complete,
            truncated: guard.truncated,
            ranks: guard.ranks.clone(),
        }
    }

    /// Cancels the background traversal. Idempotent; also fired on `Drop`.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.end.run();
    }
}

impl Drop for FileSearch {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Spawns the streaming traversal of `root` onto the tokio runtime `handle`.
///
/// It first passes `gate` ([`WatchGate::pass`]), which holds a watched session's listing until
/// the watch on `root` is live, for at most the registry's wait, and logs `spawn_traversal
/// walking` at `debug` with `ahead_of_watch`, whether the listing passed the gate closed.
///
/// The listing ([`list_files`]) is blocking IO, so it runs on `spawn_blocking`. Found files
/// are published to `state` every [`SearchBounds::flush`] and once at the end,
/// each publish merging the batch into the entries by [`entry_order`] and carrying the tree
/// index extended by it (bumping `version` and calling `wake` after the write lock is dropped);
/// `cancel` is checked each iteration. On completion the remainder is merged, `complete`
/// is set (unless cancelled) with [`FileSearchState::repo_stamps`] under the same
/// write lock, and a final `wake` fires.
///
/// A listing that completes logs `file search listed` at `debug` just before that final `wake`,
/// which `WOLF_LOG` shows. `crates/wolf-core/examples/file_list_session_probe.rs` times a session
/// server's listing by it, since the server's wake goes on to encode the last update.
///
/// A git listing has no cap. The walk is BOUNDED by `bounds` (see [`SearchBounds`]) so it cannot run away
/// on a large root (e.g. a fallback walk of the entire `$HOME` tree): it stops
/// early at the entry cap or the wall-clock budget (logging a `warn!` and marking
/// [`FileSearchState::truncated`] — the result stays `complete`), never descends
/// past `max_depth`, and prunes any `skip_dirs` subtree outright. A search
/// truncated by a cap still ends `complete` (only a real `cancel` leaves it
/// incomplete); depth pruning is silent and does NOT set `truncated`.
pub(crate) fn spawn_traversal(
    root: PathBuf,
    state: Arc<RwLock<FileSearchState>>,
    cancel: Arc<AtomicBool>,
    wake: WakeFn,
    handle: tokio::runtime::Handle,
    bounds: SearchBounds,
    gate: Arc<WatchGate>,
) {
    handle.spawn_blocking(move || {
        let ahead_of_watch = !gate.pass();
        tracing::debug!(root = %root.display(), ahead_of_watch, "spawn_traversal walking");
        // Local dedup set and index, seeded from the synchronous MRU seed. The traversal is
        // the only producer after start, so local copies avoid locking per entry.
        let (mut seen, mut tree) = {
            let guard = state.read();
            (guard.seen.clone(), TreeIndex::clone(&guard.tree))
        };
        let mut batch: Vec<FileEntry> = Vec::new();
        let mut last_publish = Instant::now();

        let listing = list_files(&root, &bounds, &cancel, &mut seen, |entry, _| {
            batch.push(entry);
            if last_publish.elapsed() >= bounds.flush {
                append_batch(&state, &mut batch, &mut tree, false, false, None);
                wake();
                last_publish = Instant::now();
            }
        });

        let complete = !cancel.load(Ordering::SeqCst);
        append_batch(
            &state,
            &mut batch,
            &mut tree,
            complete,
            listing.truncated,
            Some(listing.repo_stamps),
        );
        if complete {
            tracing::debug!(root = %root.display(), "file search listed");
        }
        wake();
    });
}

/// The bounded walk of `root` under `bounds` (the module-doc traversal rules), the
/// walk rule of [`list_files`], which the initial streaming traversal
/// ([`spawn_traversal`]), the registry rescan and a content search of a git working
/// tree share, so they can never drift.
///
/// Each accepted, deduped file is handed to `emit` in discovery order, with its
/// length from [`listable_len`]. `seen`
/// is the dedup set (pre-seeded by the caller, grown in place); `cancel` is
/// checked each iteration so a dropped session stops the walk promptly. Returns
/// `true` when the walk stopped early at the entry cap or the wall-clock budget
/// (the caller's `truncated`); depth pruning stays silent, per
/// [`SearchBounds`].
fn walk_files(
    root: &Path,
    bounds: &SearchBounds,
    cancel: &AtomicBool,
    seen: &mut HashSet<PathBuf>,
    mut emit: impl FnMut(FileEntry, u64),
) -> bool {
    let started = Instant::now();
    let mut accepted: usize = 0;
    let mut truncated = false;

    // Absolute directories to prune outright, moved into the `filter_entry`
    // closure (kept `Send + Sync` so `ignore` can share it across threads).
    let skip = bounds.skip_dirs.clone();
    let walker = ignore::WalkBuilder::new(root)
        .parents(true)
        .hidden(PROJECT_IGNORE.hidden)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(PROJECT_IGNORE.dot_ignore)
        .require_git(PROJECT_IGNORE.require_git)
        .follow_links(false)
        .max_depth(Some(bounds.max_depth))
        .filter_entry(move |entry| {
            let name = entry.file_name();
            !EXCLUDED_DIR_NAMES.iter().any(|ex| name == OsStr::new(ex))
                && !skip.contains(entry.path())
        })
        .build();

    for result in walker {
        if started.elapsed() >= bounds.budget {
            truncated = true;
            tracing::warn!(
                root = %root.display(),
                budget_ms = bounds.budget.as_millis() as u64,
                accepted,
                "file search truncated: time budget exceeded"
            );
            break;
        }
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let Ok(entry) = result else {
            // A per-entry error (e.g. a permission denial) skips just that
            // entry; the walk continues.
            continue;
        };
        let path = entry.path();
        if path == root {
            continue;
        }
        if has_excluded_component(path) {
            continue;
        }
        let Some(len) = listable_len(path) else {
            continue;
        };

        let abs = path.to_path_buf();
        if seen.contains(&abs) {
            continue;
        }
        seen.insert(abs.clone());

        emit(
            FileEntry {
                path: abs,
                display: display_for(root, path),
            },
            len,
        );
        accepted += 1;
        if accepted >= bounds.max_entries {
            truncated = true;
            tracing::warn!(
                root = %root.display(),
                cap = bounds.max_entries,
                "file search truncated: entry cap reached"
            );
            break;
        }
    }

    truncated
}

/// What one listing of a root found beside its entries.
pub(crate) struct Listing {
    /// Whether the walk stopped at a cap; a git listing never does.
    truncated: bool,
    /// Each repository-state file the git listing read, with its stamp from before the read.
    repo_stamps: Vec<(PathBuf, Option<FileStamp>)>,
}

/// The listing of `root` by `specs/project-files.md`: the git rule when `root` lies in a git
/// working tree whose repository reads, else [`walk_files`] under `bounds`. Each listed file
/// is handed to `emit` with its length from [`listable_len`]. A file search lists through it,
/// and so does a content search of a git working tree.
///
/// The git rule has no cap and ignores `bounds`. A repository that fails to read logs one
/// warning and falls to the walk with the same `seen`, so nothing already emitted repeats; a
/// cancelled git listing ends with no walk.
pub(crate) fn list_files(
    root: &Path,
    bounds: &SearchBounds,
    cancel: &AtomicBool,
    seen: &mut HashSet<PathBuf>,
    mut emit: impl FnMut(FileEntry, u64),
) -> Listing {
    if let Some(git) = git_listing::discover(root) {
        let listed = git_listing::list(git, root, cancel, &mut |path| {
            accept_listed(root, path, seen, &mut emit);
        });
        match listed {
            Ok(repo_stamps) => {
                return Listing {
                    truncated: false,
                    repo_stamps,
                }
            }
            Err(_) if cancel.load(Ordering::SeqCst) => {
                return Listing {
                    truncated: false,
                    repo_stamps: Vec::new(),
                }
            }
            Err(err) => tracing::warn!(root = %root.display(), %err, "git listing failed; walking"),
        }
    }
    Listing {
        truncated: walk_files(root, bounds, cancel, seen, emit),
        repo_stamps: Vec::new(),
    }
}

/// Hands `path`, a file the git rule names under `root`, and its length to `emit` unless the
/// excluded names, [`listable_len`] or `seen` drop it.
fn accept_listed(
    root: &Path,
    path: PathBuf,
    seen: &mut HashSet<PathBuf>,
    emit: &mut impl FnMut(FileEntry, u64),
) {
    let Ok(rel) = path.strip_prefix(root) else {
        return;
    };
    if has_excluded_component(rel) {
        return;
    }
    let Some(len) = listable_len(&path) else {
        return;
    };
    if !seen.insert(path.clone()) {
        return;
    }
    emit(
        FileEntry {
            display: display_for(root, &path),
            path,
        },
        len,
    );
}

/// Sorts `batch` (draining it) by [`entry_order`] and merges it into the shared state's entries
/// with [`ListChange::apply`], as a session client applies an addition, then bumps `version`,
/// re-ranks the entries, marks the search finished when `complete`, and marks it `truncated`
/// when the walk stopped early at a cap. A non-empty batch joins the change log when it exists.
/// `repo_stamps`, when given, replaces [`FileSearchState::repo_stamps`]. `tree` adds the batch
/// before the write lock, under which a version sharing its directories goes in. The write lock
/// is held only for this short, IO-free critical section and never across a wake.
///
/// The batch's paths are also folded into [`FileSearchState::seen`], so the
/// shared set stays the FULL membership set (MRU seed + every streamed entry).
/// [`SearchRegistry::notify_fs_changed`] reads it to decide whether a
/// `BufWritePost` path is already listed; only the seed would make every `:w`
/// of a walk-discovered file trigger a spurious rescan.
fn append_batch(
    state: &Arc<RwLock<FileSearchState>>,
    batch: &mut Vec<FileEntry>,
    tree: &mut TreeIndex,
    complete: bool,
    truncated: bool,
    repo_stamps: Option<Vec<(PathBuf, Option<FileStamp>)>>,
) {
    batch.sort_by(entry_order);
    tree.add(batch);
    let index = Arc::new(tree.clone());
    let change = ListChange {
        removed: Vec::new(),
        added: std::mem::take(batch),
    };
    let mut guard = state.write();
    for entry in &change.added {
        guard.seen.insert(entry.path.clone());
    }
    if !change.is_empty() {
        if let Some(log) = &mut guard.log {
            log.push(change.clone());
        }
    }
    let applied = change.apply(&mut guard.entries);
    debug_assert!(applied, "an addition always applies");
    let ranks = ranks_in(&guard.entries, &guard.recent);
    guard.ranks = ranks;
    guard.tree = index;
    guard.version += 1;
    if complete {
        guard.complete = true;
    }
    if truncated {
        guard.truncated = true;
    }
    if let Some(stamps) = repo_stamps {
        guard.repo_stamps = stamps;
    }
}

/// True if any component of `path` is one of [`EXCLUDED_DIR_NAMES`] (a defensive
/// backstop in addition to the walker's `filter_entry` pruning of those subtrees).
fn has_excluded_component(path: &Path) -> bool {
    path.components().any(|c| {
        matches!(c, Component::Normal(name) if EXCLUDED_DIR_NAMES.iter().any(|ex| name == OsStr::new(ex)))
    })
}

/// Builds the [`FileEntry::display`] for `path`: relative to `root` when under it
/// (using the platform separator), otherwise the full path string as a fallback.
fn display_for(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// Classifies a traversal entry: a plain file's length, a symlink's target length
/// when the target is a plain file, and `None` for directories and broken or
/// directory symlinks, which are dropped.
fn listable_len(path: &Path) -> Option<u64> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let file_type = meta.file_type();
    if file_type.is_file() {
        Some(meta.len())
    } else if file_type.is_symlink() {
        // `metadata` follows the link; keep only if it resolves to a plain file.
        std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len())
    } else {
        None
    }
}

/// The pure rescan decision: should a batch of `wolf_fs_changed` paths trigger
/// a rescan of the session rooted at `root`?
///
/// `force` (a `BufFilePost` rename, a `BufDelete`, a watcher remove or rename,
/// a `.gitignore` edit, or a changed repository-state file) always rescans — the filesystem may have LOST a
/// listed file, which no membership check can see. Otherwise (`BufWritePost`,
/// or a watcher create or modify) a rescan runs only when some path lies under
/// `root` AND is absent from the session's `seen` set, so a `:w` of an
/// already-listed file costs nothing. `paths` and `seen` hold absolute,
/// already-canonicalized paths; a canonicalization mismatch upstream fails open
/// to an extra (harmless) rescan.
///
/// A `listing_truncated` session lacks files by design, so a path's absence
/// from `seen` is no news of a new file and its rescan would produce the same
/// truncated list: only a forced event rescans it.
pub(crate) fn needs_rescan(
    force: bool,
    listing_truncated: bool,
    paths: &[PathBuf],
    root: &Path,
    seen: &HashSet<PathBuf>,
) -> bool {
    if force {
        return true;
    }
    if listing_truncated {
        return false;
    }
    paths
        .iter()
        .any(|p| p.starts_with(root) && !seen.contains(p))
}

/// One live [`FileSearch`] session as the [`SearchRegistry`] sees it: strong
/// handles to the session's shared state and cancel flag, plus everything a
/// rescan needs to list it again (root, bounds, wake, MRU store).
///
/// The strong `Arc`s are safe because the session's OWN liveness signal is the
/// `cancel` flag ([`FileSearch::drop`] sets it), which the registry treats as
/// "dead, prune me" on every notify — a dropped session never lingers past the
/// next fs event, and a pruned entry drops the state with it.
pub(crate) struct SessionEntry {
    /// The session's shared result state (the same lock [`FileSearch::read`]
    /// guards).
    state: Arc<RwLock<FileSearchState>>,
    /// The session's cancel flag: set by [`FileSearch::cancel`]/`Drop`. Doubles
    /// as the registry's liveness test AND the mid-listing abort check.
    cancel: Arc<AtomicBool>,
    /// The traversal root the session was started with.
    root: PathBuf,
    /// The caps the initial traversal ran under; a rescan that walks does so
    /// under the SAME caps so the swapped list is comparable to the original.
    bounds: SearchBounds,
    /// The session's wake, fired once per swap (after the write lock drops).
    wake: WakeFn,
    /// The global MRU store (cheap `Arc`-backed clone). A rescan re-seeds from
    /// `recent(&root)`, which also prunes rows for since-deleted files.
    mru: MruStore,
    /// `true` while a rescan is running for this session (only one runs at
    /// a time).
    rescan_running: AtomicBool,
    /// Set when a rescan is requested; a rescan that finishes with this still set
    /// re-runs once, so a request landing mid-listing is never lost.
    rescan_dirty: AtomicBool,
    /// `true` when the filesystem watcher keeps `root` watched for this session
    /// ([`fs_watch_from_env`]). Off, the session still receives every event the
    /// registry is notified of, but its root adds no watch.
    watch: bool,
    /// The gate the first listing passes, which [`SearchRegistry::register`] sets.
    gate: Arc<WatchGate>,
    /// Set when the watch on `root` went live after the first listing passed its gate, so a
    /// change in between owes a catch-up ([`rescan_session`]).
    catch_up: AtomicBool,
}

impl SessionEntry {
    /// Assembles a registry entry for a just-started session (the traversal
    /// having been spawned against the same `state`/`cancel` handles). `watch`
    /// asks the registry's watcher to watch `root` while the session lives.
    pub(crate) fn new(
        state: Arc<RwLock<FileSearchState>>,
        cancel: Arc<AtomicBool>,
        root: PathBuf,
        bounds: SearchBounds,
        wake: WakeFn,
        mru: MruStore,
        watch: bool,
    ) -> Self {
        Self {
            state,
            cancel,
            root,
            bounds,
            wake,
            mru,
            rescan_running: AtomicBool::new(false),
            rescan_dirty: AtomicBool::new(false),
            watch,
            gate: Arc::new(WatchGate::unwatched()),
            catch_up: AtomicBool::new(false),
        }
    }
}

/// Holds a watched session's first listing until the watch on its root is live, for at most its
/// `wait`. The watcher thread opens it once that watch is live, has failed or will not be made,
/// so a listing never waits out its `wait` for a watch that does not come.
pub(crate) struct WatchGate {
    /// Where the gate stands.
    state: Mutex<Gate>,
    /// Notified when the watcher thread opens the gate.
    signal: Condvar,
    /// The longest the listing waits.
    wait: Duration,
}

/// Where a [`WatchGate`] stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Gate {
    /// Neither has the listing passed nor the watcher thread opened it.
    Closed,
    /// The watcher thread opened it, before the listing passed or with no listing to hold.
    Open,
    /// The listing passed it closed, when its wait ran out.
    Passed,
}

impl WatchGate {
    /// A gate the listing passes at once: its session has no watch to wait for.
    fn unwatched() -> Self {
        Self {
            state: Mutex::new(Gate::Open),
            signal: Condvar::new(),
            wait: Duration::ZERO,
        }
    }

    /// A closed gate, which holds the listing for at most `wait`.
    fn closed(wait: Duration) -> Self {
        Self {
            state: Mutex::new(Gate::Closed),
            signal: Condvar::new(),
            wait,
        }
    }

    /// Waits until the gate opens or its wait runs out, and returns whether it opened. A gate
    /// still closed then is marked passed.
    fn pass(&self) -> bool {
        let deadline = Instant::now() + self.wait;
        let mut state = self.state.lock();
        while *state == Gate::Closed {
            if self.signal.wait_until(&mut state, deadline).timed_out() {
                *state = Gate::Passed;
            }
        }
        *state == Gate::Open
    }

    /// Opens the gate, and returns whether it held the listing still, which then lists under the
    /// watch. `false` when the listing had passed it, or it was already open.
    fn open(&self) -> bool {
        let mut state = self.state.lock();
        let held = *state == Gate::Closed;
        if held {
            *state = Gate::Open;
            self.signal.notify_all();
        }
        held
    }
}

/// Coalesced `wolf_fs_changed` state accumulated until the burst's rescan
/// decision is due ([`Pending::due`]).
#[derive(Default)]
struct Pending {
    /// The (canonicalized-where-possible) absolute paths reported so far.
    paths: Vec<PathBuf>,
    /// `true` when any event in the burst was a rename/delete (`force`).
    force: bool,
    /// `true` while a flush task waits for the burst's decision to fall due (at
    /// most one at a time).
    scheduled: bool,
    /// The burst's first event; `None` between bursts.
    first: Option<Instant>,
    /// The burst's latest event; `None` between bursts.
    last: Option<Instant>,
}

impl Pending {
    /// When the burst's decision is due: once it has been quiet for `debounce`,
    /// or `max_wait` after its first event, whichever comes first. `None`
    /// between bursts.
    fn due(&self, debounce: Duration, max_wait: Duration) -> Option<Instant> {
        let quiet = self.last? + debounce;
        let cap = self.first? + max_wait;
        Some(quiet.min(cap))
    }
}

/// The registry of live [`FileSearch`] sessions, driving the fs-event rescan.
///
/// Owned by `WolfCore` (one per core) and cloned into the redraw handler, which
/// calls [`notify_fs_changed`](Self::notify_fs_changed) for every
/// `wolf_fs_changed` notification; the registry's own filesystem watcher calls
/// it too, for each event the walk could list and each repository-state file a
/// git listing recorded that changed. Sessions self-register from
/// `WolfCore::start_file_search`; an entry whose `cancel` flag is set is dead
/// and pruned on every notify. Notifications are DEBOUNCED registry-wide on a
/// trailing edge: a burst is decided once it has gone [`RESCAN_DEBOUNCE_DEFAULT`]
/// (`WOLF_RESCAN_DEBOUNCE_MS`) without an event, or [`RESCAN_MAX_WAIT_WINDOWS`]
/// windows after its first event. Then each surviving session decides via
/// [`needs_rescan`] and rescans with list-then-swap: collect into a local
/// `Vec` in [`entry_order`] and take its [`ListChange`] against the entries, then, when that
/// change is not empty or `truncated` differs, replace `entries`/`seen`/`tree`/
/// `truncated`/`ranks`, bump `version` and log the change under one short write lock, firing the
/// session wake after the lock drops. When only the ranks differ it replaces
/// `ranks` alone.
pub struct SearchRegistry {
    /// The core's tokio runtime handle: the debounce timer runs on it and each
    /// rescan walk runs on its blocking pool.
    handle: tokio::runtime::Handle,
    /// How long a burst must go without an event before its rescan decision.
    debounce: Duration,
    /// The longest a burst waits for its decision, from its first event:
    /// `debounce` times [`RESCAN_MAX_WAIT_WINDOWS`].
    max_wait: Duration,
    /// The live sessions. A brief `Mutex`, never held across IO or a wake.
    sessions: Mutex<Vec<Arc<SessionEntry>>>,
    /// The burst being coalesced. A brief `Mutex`, never held across IO.
    pending: Mutex<Pending>,
    /// The watcher thread's inbox; `None` when the thread could not be spawned.
    watch_tx: Option<Sender<WatchMsg>>,
    /// Wakes the `wolf-repo-poll` thread when a watched session registers, and ends it by
    /// disconnecting when the registry drops; `None` when the thread could not be spawned.
    poll_tx: Option<Sender<()>>,
    /// How long a watched session's first listing waits for the watch on its root.
    watch_wait: Duration,
}

impl SearchRegistry {
    /// Creates an empty registry driving rescans on `handle`, with the debounce
    /// window read from `WOLF_RESCAN_DEBOUNCE_MS` (unset / unparsable / zero
    /// falls back to [`RESCAN_DEBOUNCE_DEFAULT`] — the `> 0` guard mirrors
    /// [`SearchBounds::from_env`]).
    ///
    /// Also spawns two threads, which hold only a `Weak`, so neither keeps the
    /// registry alive, and which exit when the registry drops:
    ///
    /// - `wolf-fs-watch`, which watches the root of every live session registered
    ///   with `watch` set (`WOLF_FS_WATCH`, read per search). If it cannot be
    ///   spawned, one warning is logged, and the nvim `wolf_fs_changed` triggers
    ///   and the repository-state poll remain the only sources of rescans.
    /// - `wolf-repo-poll`, which polls the watched sessions' repository-state files
    ///   ([`repo_poll_thread`]). If it cannot be spawned, one warning is logged, and
    ///   a `git add` or a checkout waits for an nvim trigger.
    ///
    /// A watched session's first listing waits for the watch on its root for
    /// [`FS_WATCH_WAIT_DEFAULT`], or `WOLF_FS_WATCH_WAIT_MS`. The watcher thread waits
    /// `WOLF_FS_WATCH_DELAY_MS` before each new watch, none when it is unset: a
    /// test holds a watch back with it, to change the tree after a listing starts.
    /// `WOLF_FS_WATCH_FED` trimmed equal to `1` makes it a fed watcher, which makes no
    /// `notify` watcher and takes only the events [`Self::feed`] hands it: a test
    /// drives the watcher's rules with it where a backend's delivery is not
    /// deterministic, as FSEvents' is not.
    pub(crate) fn new(handle: tokio::runtime::Handle) -> Arc<Self> {
        let debounce = std::env::var("WOLF_RESCAN_DEBOUNCE_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&ms| ms > 0)
            .map(Duration::from_millis)
            .unwrap_or(RESCAN_DEBOUNCE_DEFAULT);
        let watch_wait = millis_from_env("WOLF_FS_WATCH_WAIT_MS").unwrap_or(FS_WATCH_WAIT_DEFAULT);
        let delay = millis_from_env("WOLF_FS_WATCH_DELAY_MS").unwrap_or(Duration::ZERO);
        let fed = matches!(std::env::var("WOLF_FS_WATCH_FED"), Ok(v) if v.trim() == "1");
        Arc::new_cyclic(|registry| {
            let (tx, rx) = mpsc::channel();
            let thread_registry = registry.clone();
            let callback_tx = tx.clone();
            let spawned = std::thread::Builder::new()
                .name("wolf-fs-watch".into())
                .spawn(move || watch_thread(thread_registry, rx, callback_tx, delay, fed));
            let watch_tx = match spawned {
                Ok(_) => Some(tx),
                Err(err) => {
                    tracing::warn!(
                        %err,
                        "fs watcher thread failed to spawn; external changes wait for an nvim trigger"
                    );
                    None
                }
            };
            let (poll_tx, poll_rx) = mpsc::channel();
            let poll_registry = registry.clone();
            let spawned = std::thread::Builder::new()
                .name("wolf-repo-poll".into())
                .spawn(move || repo_poll_thread(poll_registry, poll_rx));
            let poll_tx = match spawned {
                Ok(_) => Some(poll_tx),
                Err(err) => {
                    tracing::warn!(
                        %err,
                        "repository-state poll thread failed to spawn; a `git add` or checkout \
                         waits for an nvim trigger"
                    );
                    None
                }
            };
            Self {
                handle,
                debounce,
                max_wait: debounce * RESCAN_MAX_WAIT_WINDOWS,
                sessions: Mutex::new(Vec::new()),
                pending: Mutex::new(Pending::default()),
                watch_tx,
                poll_tx,
                watch_wait,
            }
        })
    }

    /// Registers a live session, pruning dead ones (cancel flag set) under the
    /// same lock. Register is the only hook that runs on picker-open, so it
    /// must prune here: without fs events, [`Self::notify_fs_changed`] never
    /// fires, and a browse-only session would otherwise accumulate dead
    /// entries — each holding a strong `Arc` to its search state — unboundedly.
    ///
    /// After the lock drops it asks the watcher thread to reconcile its watched
    /// roots with the live entries; the watch itself happens on that thread. A
    /// session with `watch` set also wakes the `wolf-repo-poll` thread, which blocks
    /// while no such session lives.
    ///
    /// Returns the gate the session's first listing passes ([`spawn_traversal`]): closed
    /// for the registry's wait when the session is watched and the watcher thread runs,
    /// which opens it, and open otherwise.
    pub(crate) fn register(&self, mut entry: SessionEntry) -> Arc<WatchGate> {
        let watch = entry.watch;
        let gate = if watch && self.watch_tx.is_some() {
            Arc::new(WatchGate::closed(self.watch_wait))
        } else {
            Arc::new(WatchGate::unwatched())
        };
        entry.gate = Arc::clone(&gate);
        {
            let mut sessions = self.sessions.lock();
            sessions.retain(|s| !s.cancel.load(Ordering::SeqCst));
            sessions.push(Arc::new(entry));
        }
        self.send_watch(WatchMsg::Reconcile);
        if let Some(tx) = self.poll_tx.as_ref().filter(|_| watch) {
            let _ = tx.send(());
        }
        gate
    }

    /// Folds one `wolf_fs_changed` event into the pending burst, marking it the
    /// burst's latest, and (on the first event of a burst) schedules the flush,
    /// which waits until [`Pending::due`] before it decides.
    ///
    /// `path` is the reported absolute path (canonicalized by the caller where
    /// possible); `force` is `true` for renames/deletes (`BufFilePost` /
    /// `BufDelete`, or a watcher remove or rename) and for a `.gitignore` edit,
    /// which rescan unconditionally. Dead sessions (cancel flag set) are pruned
    /// here, on every notify, so a closed picker/tree stops costing walks after
    /// at most one more event; a prune that removes an entry asks the watcher
    /// to reconcile, which unwatches a root no live session needs. Each mutex
    /// guard is bound to its own short scope; nothing slow runs under either
    /// lock.
    pub(crate) fn notify_fs_changed(self: &Arc<Self>, path: PathBuf, force: bool) {
        let pruned = {
            let mut sessions = self.sessions.lock();
            let before = sessions.len();
            sessions.retain(|s| !s.cancel.load(Ordering::SeqCst));
            sessions.len() != before
        };
        if pruned {
            self.send_watch(WatchMsg::Reconcile);
        }

        let schedule = {
            let now = Instant::now();
            let mut pending = self.pending.lock();
            pending.paths.push(path);
            pending.force |= force;
            pending.last = Some(now);
            if pending.scheduled {
                false
            } else {
                pending.scheduled = true;
                pending.first = Some(now);
                true
            }
        };

        if schedule {
            let registry = Arc::clone(self);
            let (debounce, max_wait) = (self.debounce, self.max_wait);
            self.handle.spawn(async move {
                loop {
                    let due = registry.pending.lock().due(debounce, max_wait);
                    match due {
                        Some(at) if Instant::now() < at => {
                            tokio::time::sleep_until(at.into()).await;
                        }
                        _ => break,
                    }
                }
                registry.flush_pending();
            });
        }
    }

    /// Drains the coalesced burst and requests a rescan of every live session
    /// whose [`needs_rescan`] says the burst could have changed its listing.
    ///
    /// Runs on the tokio runtime once the burst's decision is due. The pending
    /// state is taken (and `scheduled`, `first` and `last` cleared) under one
    /// brief lock, so an event arriving after the take starts a fresh burst
    /// with its own flush. The
    /// per-session decision reads the session's `seen` under a read guard bound
    /// to a local, dropped before the rescan is requested.
    fn flush_pending(self: &Arc<Self>) {
        let (paths, force) = {
            let mut pending = self.pending.lock();
            pending.scheduled = false;
            pending.first = None;
            pending.last = None;
            (
                std::mem::take(&mut pending.paths),
                std::mem::replace(&mut pending.force, false),
            )
        };

        let sessions: Vec<Arc<SessionEntry>> = self.sessions.lock().clone();
        for entry in sessions {
            let decision = {
                let guard = entry.state.read();
                needs_rescan(force, guard.truncated, &paths, &entry.root, &guard.seen)
                // Read guard drops here, before any rescan work.
            };
            if decision {
                request_rescan(entry, &self.handle);
            }
        }
    }

    /// The roots the watcher should cover: each live entry with `watch` set,
    /// grouped by root, with the bounds merged most permissively (largest
    /// `max_depth`, intersection of `skip_dirs`) so no session on a root misses
    /// an event its own walk would list. Takes only the `sessions` lock.
    fn watched_roots(&self) -> HashMap<PathBuf, SearchBounds> {
        let sessions = self.sessions.lock();
        let mut roots: HashMap<PathBuf, SearchBounds> = HashMap::new();
        for entry in sessions.iter() {
            if !entry.watch || entry.cancel.load(Ordering::SeqCst) {
                continue;
            }
            match roots.get_mut(&entry.root) {
                Some(merged) => {
                    merged.max_depth = merged.max_depth.max(entry.bounds.max_depth);
                    merged
                        .skip_dirs
                        .retain(|d| entry.bounds.skip_dirs.contains(d));
                }
                None => {
                    roots.insert(entry.root.clone(), entry.bounds.clone());
                }
            }
        }
        roots
    }

    /// The repository-state stamps of every live session with `watch` set, each read under a
    /// brief read guard; a path recorded by several sessions appears once per session.
    fn repo_stamps(&self) -> Vec<(PathBuf, Option<FileStamp>)> {
        let sessions: Vec<Arc<SessionEntry>> = self.sessions.lock().clone();
        let mut stamps = Vec::new();
        for entry in sessions {
            if !entry.watch || entry.cancel.load(Ordering::SeqCst) {
                continue;
            }
            stamps.extend(entry.state.read().repo_stamps.iter().cloned());
        }
        stamps
    }

    /// Whether a live session has `watch` set, under a brief lock.
    fn watches_any(&self) -> bool {
        self.sessions
            .lock()
            .iter()
            .any(|entry| entry.watch && !entry.cancel.load(Ordering::SeqCst))
    }

    /// Each live session with `watch` set, under a brief lock.
    fn watched_sessions(&self) -> Vec<Arc<SessionEntry>> {
        self.sessions
            .lock()
            .iter()
            .filter(|entry| entry.watch && !entry.cancel.load(Ordering::SeqCst))
            .cloned()
            .collect()
    }

    /// Hands `msg` to the watcher thread. A send never blocks; it fails only
    /// once the thread has exited, which leaves nothing to tell.
    fn send_watch(&self, msg: WatchMsg) {
        if let Some(tx) = &self.watch_tx {
            let _ = tx.send(msg);
        }
    }

    /// Hands `event` to the watcher thread as its backend's own, for a fed watcher
    /// (`WOLF_FS_WATCH_FED`); [`Watching::on_fed`] judges it.
    pub(crate) fn feed(&self, event: notify::Event) {
        self.send_watch(WatchMsg::Fed(event, Instant::now()));
    }
}

impl Drop for SearchRegistry {
    /// Stops the watcher thread. Its channel never disconnects on its own,
    /// because the thread keeps a sender for the watcher's callback. Dropping
    /// `poll_tx` disconnects the `wolf-repo-poll` thread's channel, which ends it.
    fn drop(&mut self) {
        self.send_watch(WatchMsg::Shutdown);
    }
}

/// Requests a rescan of `entry`, spawning the walk on the blocking pool unless
/// one is already running (in which case the running walk re-runs once at the
/// end — that is what `rescan_dirty` records).
fn request_rescan(entry: Arc<SessionEntry>, handle: &tokio::runtime::Handle) {
    entry.rescan_dirty.store(true, Ordering::SeqCst);
    run_rescans(entry, handle);
}

/// Requests a catch-up of `entry`, whose first listing passed its gate before the watch on its
/// root went live, on the worker [`request_rescan`] uses. A rescan asked for beside it is a full
/// one, which covers the catch-up.
fn request_catch_up(entry: Arc<SessionEntry>, handle: &tokio::runtime::Handle) {
    entry.catch_up.store(true, Ordering::SeqCst);
    run_rescans(entry, handle);
}

/// Spawns `entry`'s rescan worker on the blocking pool unless one is running, which then takes
/// the request its caller flagged. The worker runs [`rescan_session`] while `rescan_dirty` or
/// `catch_up` is set, as a catch-up only when `rescan_dirty` is not.
///
/// The caller sets its flag BEFORE the running CAS, so a request that loses the race to a
/// finishing worker is still observed: the finisher re-checks both flags after clearing
/// `rescan_running` and loops if it can re-acquire the run flag.
fn run_rescans(entry: Arc<SessionEntry>, handle: &tokio::runtime::Handle) {
    if entry
        .rescan_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    handle.spawn_blocking(move || loop {
        loop {
            let full = entry.rescan_dirty.swap(false, Ordering::SeqCst);
            let catch_up = entry.catch_up.swap(false, Ordering::SeqCst);
            if !full && !catch_up {
                break;
            }
            rescan_session(&entry, !full);
        }
        entry.rescan_running.store(false, Ordering::SeqCst);
        // A request landing between the flag checks and the store spawned nothing, so re-check;
        // whoever wins the CAS on the run flag owns the next iteration.
        let requested =
            entry.rescan_dirty.load(Ordering::SeqCst) || entry.catch_up.load(Ordering::SeqCst);
        if requested
            && entry
                .rescan_running
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            continue;
        }
        break;
    });
}

/// One rescan of a live session: list-then-swap.
///
/// Waits ([`RESCAN_COMPLETE_POLL`] cadence, until the session is cancelled) for
/// the INITIAL traversal to reach `complete`, so a swap never races
/// [`append_batch`]. Then re-seeds from
/// `MruStore::recent(&root)` (which prunes rows for since-deleted files) and
/// lists again into a LOCAL vec via [`list_files`] (no lock held across IO), sorted by
/// [`entry_order`].
///
/// It takes the listing's [`ListChange`] against the entries. When that change is empty and
/// `truncated` is the same, it keeps `entries` and their tree, and replaces only
/// [`FileSearchState::ranks`], bumping `version`, when the fresh seed ranks them
/// differently; an equal result (a no-op, e.g. `:bdelete` of a still-existing
/// file) bumps nothing. Otherwise it applies the change to the tree index, whose version
/// shares every directory the change leaves untouched, and swaps the listing in as `entries`,
/// with `seen`/`tree`/`truncated`/`ranks`, bumps `version` and logs the change under one short
/// write lock, keeping `complete = true`. [`FileSearchState::repo_stamps`]
/// is replaced under the write lock either way. The session wake fires once,
/// strictly after the lock drops, when anything was replaced.
///
/// A `catch_up` rescan, asked for only because the first listing passed its gate before the
/// watch on the root went live, lists nothing when [`catch_up_skipped`] says so, and logs
/// `catch-up skipped` at `debug` instead.
///
/// It logs `rescanning file search` at `debug`, with `catch_up`, once the first listing is
/// complete, and `file search relisted`, with `swapped`, `reranked`, the change's `removed` and
/// `added` counts and `tree_us`, the microseconds its tree index took (`0` when it did not swap),
/// once the lock drops and before any wake; `WOLF_LOG` shows both.
/// `crates/wolf-core/examples/file_list_session_probe.rs` times a session server's re-list by
/// them, since the server's wake goes on to send the change.
fn rescan_session(entry: &SessionEntry, catch_up: bool) {
    loop {
        if entry.cancel.load(Ordering::SeqCst) {
            return;
        }
        let complete = {
            let guard = entry.state.read();
            guard.complete
            // Read guard drops here (never held across the sleep below).
        };
        if complete {
            break;
        }
        std::thread::sleep(RESCAN_COMPLETE_POLL);
    }

    if catch_up && catch_up_skipped(&entry.state.read()) {
        tracing::debug!(root = %entry.root.display(), "catch-up skipped");
        return;
    }
    tracing::debug!(root = %entry.root.display(), catch_up, "rescanning file search");

    // Fresh MRU seed, then the shared listing, all into locals — the state lock is
    // untouched until the swap.
    let recent = entry.mru.recent(&entry.root);
    let mut seen: HashSet<PathBuf> = recent.iter().map(|e| e.path.clone()).collect();
    let mut listed = recent.clone();
    let Listing {
        truncated,
        repo_stamps,
    } = list_files(
        &entry.root,
        &entry.bounds,
        &entry.cancel,
        &mut seen,
        |file, _| listed.push(file),
    );

    // A cancelled listing is partial; swapping it in would LOSE listed files.
    if entry.cancel.load(Ordering::SeqCst) {
        return;
    }

    listed.sort_by(entry_order);
    let ranks = ranks_in(&listed, &recent);
    // A rescan is the only writer here, so the read can decide the write.
    let (change, same_truncated, gone, tree) = {
        let guard = entry.state.read();
        let change = ListChange::between(&guard.entries, &listed);
        let gone: Vec<FileEntry> = change
            .removed
            .iter()
            .map(|&i| guard.entries[i].clone())
            .collect();
        (
            change,
            guard.truncated == truncated,
            gone,
            Arc::clone(&guard.tree),
        )
    };
    let (removed, added) = (change.removed.len(), change.added.len());

    let (swapped, reranked, tree_us) = if change.is_empty() && same_truncated {
        let mut guard = entry.state.write();
        // Set in both branches: after a commit the stamps differ while the listing is equal.
        guard.repo_stamps = repo_stamps;
        guard.recent = recent;
        let reranked = guard.ranks != ranks;
        if reranked {
            guard.ranks = ranks;
            guard.version += 1;
        }
        (false, reranked, 0)
        // Write lock drops here, before the wake.
    } else {
        let started = Instant::now();
        let tree = if change.is_empty() {
            tree
        } else {
            let mut next = TreeIndex::clone(&tree);
            next.add(&change.added);
            next.remove(&listed, &gone);
            Arc::new(next)
        };
        let tree_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let mut guard = entry.state.write();
        guard.repo_stamps = repo_stamps;
        guard.entries = listed;
        guard.seen = seen;
        guard.tree = tree;
        guard.truncated = truncated;
        guard.recent = recent;
        guard.ranks = ranks;
        guard.version += 1;
        if !change.is_empty() {
            if let Some(log) = &mut guard.log {
                log.push(change);
            }
        }
        (true, false, tree_us)
    };
    tracing::debug!(
        root = %entry.root.display(),
        swapped,
        reranked,
        removed,
        added,
        tree_us,
        "file search relisted"
    );
    if swapped || reranked {
        (entry.wake)();
    }
}

/// Whether a catch-up of a session whose complete listing is `state` lists nothing: a truncated
/// walk's re-walk would reproduce the same list, as [`needs_rescan`] holds for an unforced event,
/// and off macOS the repository-state poll covers a git listing, whose stamps predate its read.
fn catch_up_skipped(state: &FileSearchState) -> bool {
    state.truncated || (cfg!(not(target_os = "macos")) && !state.repo_stamps.is_empty())
}

/// The ranks of `recent`, most recent first, at each entry's position in `entries`, which are
/// in [`entry_order`]. An entry that `entries` lacks gets no rank.
fn ranks_in(entries: &[FileEntry], recent: &[FileEntry]) -> MruRanks {
    MruRanks::new(recent.iter().enumerate().filter_map(|(rank, file)| {
        let index = entries.binary_search_by(|e| entry_order(e, file)).ok()?;
        Some((index, u32::try_from(rank).unwrap_or(u32::MAX)))
    }))
}

/// A message to the `wolf-fs-watch` thread.
enum WatchMsg {
    /// The live entries changed: re-derive the watched roots from them.
    Reconcile,
    /// One event from the `notify` watcher, passed on untouched by its callback with the instant
    /// the callback got it.
    Event(notify::Result<notify::Event>, Instant),
    /// One event handed in by [`SearchRegistry::feed`], with the instant it was fed, which
    /// [`Watching::on_fed`] takes as the backend's own.
    Fed(notify::Event, Instant),
    /// The registry dropped: exit.
    Shutdown,
}

/// The body of the `wolf-fs-watch` thread, which makes every `watch` and
/// `unwatch` call. A recursive inotify watch walks the whole tree, so it must
/// never run on a front-end's thread or under the registry's locks; and
/// notify's `watch` waits on the backend thread that runs the callback, which
/// is why the callback only forwards into this thread's channel.
///
/// The thread exits on [`WatchMsg::Shutdown`] or once `registry` no longer
/// upgrades, and upgrades it only for the brief registry calls, never across a
/// `watch`. With `fed` set it makes no `notify` watcher ([`Watching::reconcile`]).
fn watch_thread(
    registry: Weak<SearchRegistry>,
    rx: Receiver<WatchMsg>,
    callback_tx: Sender<WatchMsg>,
    delay: Duration,
    fed: bool,
) {
    let mut watching = Watching::new(callback_tx, delay, fed);
    while let Ok(msg) = rx.recv() {
        let live = match msg {
            WatchMsg::Shutdown => false,
            WatchMsg::Reconcile => watching.reconcile(&registry),
            WatchMsg::Event(res, at) => watching.on_event(&registry, res, at),
            WatchMsg::Fed(event, at) => watching.on_fed(&registry, event, at),
        };
        if !live {
            break;
        }
    }
}

/// The body of the `wolf-repo-poll` thread, which runs [`RepoPoll::poll_repo_state`] once every
/// [`REPO_STATE_POLL`] while a live session has `watch` set, and blocks on `rx` while none does
/// until [`SearchRegistry::register`] wakes it.
///
/// It makes no watcher call, so nothing the `wolf-fs-watch` thread waits on delays a re-list past
/// the poll's period: notify's watch, unwatch or drop, which on macOS start or stop an FSEvents
/// stream, or a burst of events. It exits once `rx` disconnects, when the registry drops, or once
/// `registry` no longer upgrades, and upgrades it only for the brief registry calls.
fn repo_poll_thread(registry: Weak<SearchRegistry>, rx: Receiver<()>) {
    let mut poll = RepoPoll::new();
    // Blocks before its first upgrade, which fails until `Arc::new_cyclic` has made the registry.
    let mut watched = false;
    loop {
        let woken = if watched {
            match rx.recv_timeout(REPO_STATE_POLL) {
                Ok(()) | Err(RecvTimeoutError::Timeout) => true,
                Err(RecvTimeoutError::Disconnected) => false,
            }
        } else {
            rx.recv().is_ok()
        };
        if !woken {
            return;
        }
        let Some(live) = registry.upgrade() else {
            return;
        };
        watched = live.watches_any();
        drop(live);
        if watched && poll.last_poll.elapsed() >= REPO_STATE_POLL {
            poll.last_poll = Instant::now();
            if !poll.poll_repo_state(&registry) {
                return;
            }
        }
    }
}

/// What the `wolf-repo-poll` thread owns. Only that thread touches it, so none of it is locked.
struct RepoPoll {
    /// Each repository-state path last forwarded by [`RepoPoll::poll_repo_state`], with the
    /// stamp it was forwarded for, so one change is forwarded once.
    forwarded: HashMap<PathBuf, Option<FileStamp>>,
    /// When the repository-state files were last polled.
    last_poll: Instant,
}

impl RepoPoll {
    fn new() -> Self {
        Self {
            forwarded: HashMap::new(),
            last_poll: Instant::now(),
        }
    }

    /// Stamps each repository-state file the watched sessions' git listings recorded
    /// ([`SearchRegistry::repo_stamps`]) and forwards, as `force`, each whose stamp differs from
    /// the recorded one, once per new stamp. Returns `false` once the registry is gone.
    ///
    /// The watcher drops every event under `.git/`, and a `.gitignore` above a session's root
    /// lies outside its watch, so a checkout, a `git add` or an exclude edit reaches the sessions
    /// only through this poll.
    fn poll_repo_state(&mut self, registry: &Weak<SearchRegistry>) -> bool {
        let Some(live) = registry.upgrade() else {
            return false;
        };
        let recorded = live.repo_stamps();
        drop(live);
        let mut changes: Vec<(PathBuf, bool)> = Vec::new();
        for (path, stamp) in &recorded {
            let now = FileStamp::of(path);
            if now != *stamp && self.forwarded.get(path) != Some(&now) {
                self.forwarded.insert(path.clone(), now);
                changes.push((path.clone(), true));
            }
        }
        self.forwarded
            .retain(|path, _| recorded.iter().any(|(p, _)| p == path));
        forward(registry, changes)
    }
}

/// Forwards each `(path, force)` to the registry's
/// [`notify_fs_changed`](SearchRegistry::notify_fs_changed); `false` once the
/// registry is gone.
fn forward(registry: &Weak<SearchRegistry>, changes: Vec<(PathBuf, bool)>) -> bool {
    if changes.is_empty() {
        return true;
    }
    let Some(live) = registry.upgrade() else {
        return false;
    };
    for (path, force) in changes {
        live.notify_fs_changed(path, force);
    }
    true
}

/// Everything the watcher thread owns. Only that thread touches it, so none of
/// it is locked.
struct Watching {
    /// The sender the watcher's callback clones, created lazily with the watcher.
    callback_tx: Sender<WatchMsg>,
    /// Set for a fed watcher (`WOLF_FS_WATCH_FED`), which makes no backend watcher and takes
    /// only [`WatchMsg::Fed`] events.
    fed: bool,
    /// The backend watcher, created on the first root to watch.
    watcher: Option<RecommendedWatcher>,
    /// Set when the watcher could not be created; nothing is watched again.
    disabled: bool,
    /// The roots holding a live recursive watch.
    watched: HashSet<PathBuf>,
    /// Roots whose watch failed; not retried until they leave the desired set.
    failed: HashSet<PathBuf>,
    /// One filter per desired root, judging events by that root's walk rules.
    filters: HashMap<PathBuf, WatchFilter>,
    /// Set once an event error has been logged, so a failing backend warns once.
    warned_event_error: bool,
    /// How long to wait before each new watch, `WOLF_FS_WATCH_DELAY_MS`.
    delay: Duration,
    /// The last reconcile pass that made a watch live, until an overflow is judged against it.
    fresh: Option<FreshWatch>,
}

/// A reconcile pass that made a watch live, which [`Watching::on_overflow`] judges an overflow
/// against.
struct FreshWatch {
    /// When the pass's watches were all live.
    ended: Instant,
    /// The sessions the pass gave a catch-up ([`request_catch_up`]).
    caught_up: Vec<Weak<SessionEntry>>,
}

impl FreshWatch {
    /// Whether the pass gave `entry` a catch-up.
    fn covers(&self, entry: &Arc<SessionEntry>) -> bool {
        self.caught_up
            .iter()
            .any(|caught| std::ptr::eq(caught.as_ptr(), Arc::as_ptr(entry)))
    }
}

/// Whether an overflow the watcher's callback got at `at` is the own overflow of the watches a
/// reconcile pass made live by `ended`: no later than [`OWN_OVERFLOW_GRACE`] after, and off
/// macOS, as an FSEvents stream reads no directory when it starts.
fn own_overflow(at: Instant, ended: Instant) -> bool {
    cfg!(not(target_os = "macos")) && at <= ended + OWN_OVERFLOW_GRACE
}

impl Watching {
    fn new(callback_tx: Sender<WatchMsg>, delay: Duration, fed: bool) -> Self {
        Self {
            callback_tx,
            fed,
            watcher: None,
            disabled: false,
            watched: HashSet::new(),
            failed: HashSet::new(),
            filters: HashMap::new(),
            warned_event_error: false,
            delay,
            fresh: None,
        }
    }

    /// The watcher, created on first use. A creation failure logs one warning
    /// and disables watching for the registry's lifetime. Symlinks are not
    /// followed, as the walk follows none, which also keeps inotify's recursive
    /// walk out of linked trees.
    fn watcher(&mut self) -> Option<&mut RecommendedWatcher> {
        if self.watcher.is_none() && !self.disabled {
            let tx = self.callback_tx.clone();
            let handler = move |res: notify::Result<notify::Event>| {
                let _ = tx.send(WatchMsg::Event(res, Instant::now()));
            };
            let config = notify::Config::default().with_follow_symlinks(false);
            match RecommendedWatcher::new(handler, config) {
                Ok(watcher) => self.watcher = Some(watcher),
                Err(err) => {
                    tracing::warn!(
                        %err,
                        "fs watcher failed to start; external changes wait for an nvim trigger"
                    );
                    self.disabled = true;
                }
            }
        }
        self.watcher.as_mut()
    }

    /// Re-derives the watched roots from the registry's live entries
    /// ([`SearchRegistry::watched_roots`]) rather than counting registrations,
    /// so the entries stay the one source of truth and the order of watch and
    /// unwatch requests is immaterial. Returns `false` once the registry is
    /// gone.
    ///
    /// Only the outermost desired roots are watched, since a recursive watch
    /// covers the roots under it. Every stale watch is dropped before any new
    /// one is made. See notes/crates/wolf-core/src/files.rs.md#unwatch-before-watch
    ///
    /// A watch that goes live logs `fs watch live` at `debug`. Then the [`WatchGate`] of each
    /// live watched session rooted at a desired root opens, as that root's watch is live, failed
    /// or will not be made. A session whose listing had passed its gate before a watch that went
    /// live here covered its root gets a catch-up ([`request_catch_up`]): a change between the
    /// listing's start and the watch would otherwise be lost. A pass that made a watch live is
    /// kept in [`Watching::fresh`], so that the queue overflow its own add may cause is told
    /// from another ([`Watching::on_overflow`]).
    ///
    /// A fed watcher ([`Watching::fed`]) makes no `notify` watcher and no `notify` call: a watch
    /// goes live at once, after the same delay, and a stale root is only forgotten.
    fn reconcile(&mut self, registry: &Weak<SearchRegistry>) -> bool {
        let Some(live) = registry.upgrade() else {
            return false;
        };
        let desired = live.watched_roots();
        drop(live);

        self.filters.retain(|root, _| desired.contains_key(root));
        for (root, bounds) in &desired {
            match self.filters.get_mut(root) {
                Some(filter) => filter.set_bounds(bounds),
                None => {
                    self.filters
                        .insert(root.clone(), WatchFilter::new(root.clone(), bounds));
                }
            }
        }
        self.failed.retain(|root| desired.contains_key(root));

        let mut went_live: Vec<PathBuf> = Vec::new();
        while !self.disabled {
            let effective = effective_roots(desired.keys().filter(|r| !self.failed.contains(*r)));
            let stale: Vec<PathBuf> = self.watched.difference(&effective).cloned().collect();
            for root in stale {
                self.watched.remove(&root);
                if let Some(watcher) = self.watcher.as_mut() {
                    let _ = watcher.unwatch(&root);
                }
            }
            let fresh: Vec<PathBuf> = effective.difference(&self.watched).cloned().collect();
            let mut newly_failed = false;
            for root in fresh {
                std::thread::sleep(self.delay);
                let result = if self.fed {
                    Ok(())
                } else {
                    match self.watcher() {
                        Some(watcher) => watcher.watch(&root, RecursiveMode::Recursive),
                        None => break,
                    }
                };
                match result {
                    Ok(()) => {
                        tracing::debug!(root = %root.display(), "fs watch live");
                        went_live.push(root.clone());
                        self.watched.insert(root);
                    }
                    Err(err) => {
                        tracing::warn!(
                            root = %root.display(),
                            %err,
                            "fs watch failed; external changes under this root wait for an nvim trigger"
                        );
                        // Releases the watches a recursive inotify watch made before failing.
                        if let Some(watcher) = self.watcher.as_mut() {
                            let _ = watcher.unwatch(&root);
                        }
                        self.failed.insert(root);
                        newly_failed = true;
                    }
                }
            }
            // A failed outer root leaves the roots under it uncovered; the next pass watches them.
            if !newly_failed {
                break;
            }
        }

        let ended = Instant::now();
        let Some(live) = registry.upgrade() else {
            return false;
        };
        let mut caught_up: Vec<Weak<SessionEntry>> = Vec::new();
        for entry in live.watched_sessions() {
            if !desired.contains_key(&entry.root) {
                continue;
            }
            let held = entry.gate.open();
            if !held && went_live.iter().any(|root| entry.root.starts_with(root)) {
                caught_up.push(Arc::downgrade(&entry));
                request_catch_up(entry, &live.handle);
            }
        }
        if !went_live.is_empty() {
            self.fresh = Some(FreshWatch { ended, caught_up });
        }
        true
    }

    /// Judges one watcher event, which the callback got at `at`, and forwards each path the walk
    /// could list. Returns `false` once the registry is gone.
    ///
    /// An event that asks for a rescan (inotify queue overflow, FSEvents dropped events) names no
    /// reliable path, so [`Watching::on_overflow`] handles it.
    fn on_event(
        &mut self,
        registry: &Weak<SearchRegistry>,
        res: notify::Result<notify::Event>,
        at: Instant,
    ) -> bool {
        let event = match res {
            Ok(event) => event,
            Err(err) => {
                if !self.warned_event_error {
                    self.warned_event_error = true;
                    tracing::warn!(%err, "fs watcher reported an error");
                }
                return true;
            }
        };
        if event.need_rescan() {
            return self.on_overflow(registry, at);
        }
        let Some(force) = event_force(&event.kind) else {
            return true;
        };
        let kind_dir = kind_is_dir(&event.kind);
        let changes: Vec<(PathBuf, bool)> = event
            .paths
            .into_iter()
            .filter_map(|path| self.judge(canonical_event_path(path), force, kind_dir))
            .collect();
        forward(registry, changes)
    }

    /// Judges one event fed at `at` ([`SearchRegistry::feed`]) as [`Watching::on_event`] judges
    /// a delivered one, when one of its paths lies under a root in [`Watching::watched`] or when
    /// it names no path while a root is watched, and drops it otherwise, as a backend delivers
    /// nothing from outside its watches. Returns `false` once the registry is gone.
    fn on_fed(
        &mut self,
        registry: &Weak<SearchRegistry>,
        event: notify::Event,
        at: Instant,
    ) -> bool {
        let watched = if event.paths.is_empty() {
            !self.watched.is_empty()
        } else {
            event
                .paths
                .iter()
                .any(|path| self.watched.iter().any(|root| path.starts_with(root)))
        };
        if !watched {
            return true;
        }
        self.on_event(registry, Ok(event), at)
    }

    /// Handles an event that asks for a rescan, which the callback got at `at`. Returns `false`
    /// once the registry is gone.
    ///
    /// notify's recursive inotify add opens each directory it watches while no thread reads the
    /// queue, so on a large tree the queue overflows before the watch is live, and notify reports
    /// it once the add returns. An overflow [`own_overflow`] takes for that of the last pass that
    /// made a watch live ([`Watching::fresh`]) needs nothing more in a session the pass gave a
    /// catch-up, which covers what the queue dropped: every other session is rescanned. Any other
    /// overflow forwards one desired root as `force`, which rescans every session.
    ///
    /// It logs `fs watch overflow` at `debug` for each session, with `own`, whether the session's
    /// catch-up stands for the overflow.
    fn on_overflow(&mut self, registry: &Weak<SearchRegistry>, at: Instant) -> bool {
        let Some(live) = registry.upgrade() else {
            return false;
        };
        let fresh = self
            .fresh
            .take()
            .filter(|fresh| own_overflow(at, fresh.ended));
        let sessions: Vec<Arc<SessionEntry>> = live.sessions.lock().clone();
        for entry in sessions {
            let own = fresh.as_ref().is_some_and(|fresh| fresh.covers(&entry));
            tracing::debug!(root = %entry.root.display(), own, "fs watch overflow");
            if fresh.is_some() && !own {
                request_rescan(entry, &live.handle);
            }
        }
        if fresh.is_some() {
            return true;
        }
        let Some(root) = self.filters.keys().next().cloned() else {
            return true;
        };
        live.notify_fs_changed(root, true);
        true
    }

    /// The verdict on one canonical event `path`: `Some((path, force))` when
    /// some filter admits it, `None` when every walk would skip it.
    ///
    /// A `.gitignore` a filter's walk reads changes what that walk lists, so it
    /// drops the cached rules of its directory and is forwarded as `force`. A
    /// force event (a remove or rename) also drops every cached rule at or
    /// under the path, since a moved directory takes its ignore files with it.
    /// A path that no longer exists takes its kind from the event, and when the
    /// event cannot say, either answer admits it.
    fn judge(
        &mut self,
        path: PathBuf,
        force: bool,
        kind_dir: Option<bool>,
    ) -> Option<(PathBuf, bool)> {
        if force {
            for filter in self.filters.values_mut() {
                filter.forget_under(&path);
            }
        }
        let is_dir = std::fs::symlink_metadata(&path)
            .ok()
            .map(|m| m.is_dir())
            .or(kind_dir);
        let is_gitignore = path.file_name() == Some(OsStr::new(".gitignore"));
        let mut admitted = false;
        let mut force = force;
        for filter in self.filters.values_mut() {
            if is_gitignore && filter.governs(&path) {
                if let Some(dir) = path.parent() {
                    filter.forget_dir(dir);
                }
                admitted = true;
                force = true;
            } else if !admitted {
                admitted = match is_dir {
                    Some(dir) => filter.admits(&path, dir),
                    None => filter.admits(&path, false) || filter.admits(&path, true),
                };
            }
        }
        admitted.then_some((path, force))
    }
}

/// Canonicalizes an event path the way `seen` holds the walk's paths: the
/// parent through `canonicalize`, the last component kept as is, so a
/// symlinked file keeps its own name. A path whose parent is gone stays as
/// reported.
fn canonical_event_path(path: PathBuf) -> PathBuf {
    let canonical = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => std::fs::canonicalize(parent).ok().map(|p| p.join(name)),
        _ => None,
    };
    canonical.unwrap_or(path)
}

/// Maps an event kind to the `force` flag it is forwarded with, or `None` to
/// drop it.
///
/// A remove or rename may take a listed file away, which no `seen` check can
/// see, so it forces. A create or modify does not: in an untruncated session
/// [`needs_rescan`]'s `seen` check already rescans for a path the listing
/// lacks, and a truncated session takes in a created file only at a forced
/// event. An access is dropped, because on inotify a walk's own directory and
/// `.gitignore` opens report `Access(Open)`, and forwarding them would make
/// each rescan trigger the next.
fn event_force(kind: &EventKind) -> Option<bool> {
    match kind {
        EventKind::Access(_) => None,
        EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)) => Some(true),
        _ => Some(false),
    }
}

/// Whether an event's kind says its path is a directory, for a path that no
/// longer exists to be asked. `None` when the kind does not say.
///
/// A directory create is forwarded like a file create: notify's inotify
/// backend misses files made in a new directory before its watch lands, and
/// the directory, absent from `seen`, rescans them in.
fn kind_is_dir(kind: &EventKind) -> Option<bool> {
    match kind {
        EventKind::Create(CreateKind::Folder) | EventKind::Remove(RemoveKind::Folder) => Some(true),
        EventKind::Create(CreateKind::File) | EventKind::Remove(RemoveKind::File) => Some(false),
        _ => None,
    }
}

/// The roots that need a watch of their own: each root with no strict ancestor
/// in the set, compared component-wise, so `/ab` is not under `/a`.
fn effective_roots<'a>(roots: impl IntoIterator<Item = &'a PathBuf>) -> HashSet<PathBuf> {
    let roots: Vec<&PathBuf> = roots.into_iter().collect();
    roots
        .iter()
        .filter(|root| {
            !roots
                .iter()
                .any(|other| other != *root && root.starts_with(other))
        })
        .map(|root| (*root).clone())
        .collect()
}

/// The walk's verdict on a single path under one watched root, without a walk.
///
/// [`walk_files`] decides top-down as it descends; an event arrives as one
/// path, so this replays the same decisions for it: the excluded names, the
/// depth cap, `skip_dirs`, and `ignore`'s gitignore chain for each directory
/// on the way down and for the path itself. A `cargo build` under an ignored
/// `target/` would otherwise cause a stream of rescans, and the filter can
/// only ever drop an event for a path the walk would not list.
///
/// Under the git rule the filter still judges by the walk's rules, so it drops
/// an event for a tracked file that an ignore rule matches, which the git rule
/// lists.
///
/// The per-directory rules are read on first use and cached until a remove,
/// a rename or a `.gitignore` edit invalidates them.
/// See notes/crates/wolf-core/src/files.rs.md#the-gitignore-chain
struct WatchFilter {
    /// The session root the walk starts from.
    root: PathBuf,
    /// The most permissive `max_depth` of the sessions on `root`.
    max_depth: usize,
    /// The `skip_dirs` every session on `root` shares.
    skip_dirs: HashSet<PathBuf>,
    /// The global git excludes, built as the walk builds them.
    global: Gitignore,
    /// Each directory's `.gitignore` and `.git/info/exclude` rules.
    dirs: HashMap<PathBuf, DirRules>,
}

/// One directory's ignore rules, as the walk reads them.
struct DirRules {
    /// The directory's `.gitignore`.
    gitignore: Gitignore,
    /// The directory's `.git/info/exclude`, read whether or not `.git` is a
    /// repository, as `require_git(false)` has the walk do.
    exclude: Gitignore,
}

impl DirRules {
    fn load(dir: &Path) -> Self {
        Self {
            gitignore: load_ignore_file(dir, &dir.join(".gitignore")),
            exclude: load_ignore_file(dir, &dir.join(".git").join("info").join("exclude")),
        }
    }
}

/// A matcher rooted at `dir` for the ignore file at `file`, empty when the file
/// is absent or fails to build, as `ignore`'s own `create_gitignore` does.
fn load_ignore_file(dir: &Path, file: &Path) -> Gitignore {
    let mut builder = GitignoreBuilder::new(dir);
    if file.exists() {
        // A bad line is skipped and the rest kept, as in the walk.
        let _ = builder.add(file);
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

/// A gitignore match as `Some(true)` for ignore, `Some(false)` for a whitelist
/// (`!pattern`), and `None` for no match.
fn verdict<T>(m: ignore::Match<T>) -> Option<bool> {
    match m {
        ignore::Match::None => None,
        ignore::Match::Ignore(_) => Some(true),
        ignore::Match::Whitelist(_) => Some(false),
    }
}

impl WatchFilter {
    fn new(root: PathBuf, bounds: &SearchBounds) -> Self {
        // The walk builds its global matcher relative to the process cwd.
        let global = std::env::current_dir().map_or_else(
            |_| Gitignore::empty(),
            |cwd| GitignoreBuilder::new(cwd).build_global().0,
        );
        Self {
            root,
            max_depth: bounds.max_depth,
            skip_dirs: bounds.skip_dirs.clone(),
            global,
            dirs: HashMap::new(),
        }
    }

    fn set_bounds(&mut self, bounds: &SearchBounds) {
        self.max_depth = bounds.max_depth;
        self.skip_dirs.clone_from(&bounds.skip_dirs);
    }

    /// `true` when a walk of `root` would list `path` if it were a file
    /// (`is_dir` false), or would descend into it (`is_dir` true).
    fn admits(&mut self, path: &Path, is_dir: bool) -> bool {
        let Ok(rel) = path.strip_prefix(&self.root) else {
            return false;
        };
        let depth = rel.components().count();
        if depth == 0 || depth > self.max_depth || has_excluded_component(path) {
            return false;
        }
        // `path` and each of its ancestors strictly below the root, innermost first.
        let chain: Vec<PathBuf> = path
            .ancestors()
            .take(depth)
            .map(Path::to_path_buf)
            .collect();
        if chain.iter().any(|p| self.skip_dirs.contains(p)) {
            return false;
        }
        for dir in chain.iter().skip(1).rev() {
            if self.ignored(dir, true) {
                return false;
            }
        }
        !self.ignored(path, is_dir)
    }

    /// `true` when the walk of `root` reads `gitignore`: its directory is the
    /// root or one the walk descends into, within `max_depth`.
    fn governs(&mut self, gitignore: &Path) -> bool {
        let Some(dir) = gitignore.parent() else {
            return false;
        };
        let Ok(rel) = gitignore.strip_prefix(&self.root) else {
            return false;
        };
        if rel.components().count() > self.max_depth || has_excluded_component(gitignore) {
            return false;
        }
        dir == self.root || self.admits(dir, true)
    }

    /// `ignore`'s verdict on `path`: the deepest `.gitignore` match, else the
    /// deepest `.git/info/exclude` match, else the global excludes, over every
    /// directory from the path's parent up to `/`.
    fn ignored(&mut self, path: &Path, is_dir: bool) -> bool {
        let (mut gitignore, mut exclude) = (None, None);
        let mut dir = path.parent();
        while let Some(d) = dir {
            if gitignore.is_some() && exclude.is_some() {
                break;
            }
            let rules = self
                .dirs
                .entry(d.to_path_buf())
                .or_insert_with(|| DirRules::load(d));
            if gitignore.is_none() {
                gitignore = verdict(rules.gitignore.matched(path, is_dir));
            }
            if exclude.is_none() {
                exclude = verdict(rules.exclude.matched(path, is_dir));
            }
            dir = d.parent();
        }
        gitignore
            .or(exclude)
            .or_else(|| verdict(self.global.matched(path, is_dir)))
            == Some(true)
    }

    /// Drops the cached rules of every directory at or under `path`.
    fn forget_under(&mut self, path: &Path) {
        self.dirs.retain(|dir, _| !dir.starts_with(path));
    }

    /// Drops the cached rules of `dir`.
    fn forget_dir(&mut self, dir: &Path) {
        self.dirs.remove(dir);
    }
}

// Unit tests for [`needs_rescan`]: `force` always rescans, otherwise only a path under `root`
// that is absent from `seen` does, and never in a truncated listing.
#[cfg(test)]
mod rescan_decision_tests {
    use super::*;

    /// The session root every case uses; `paths` under it are "in scope".
    fn root() -> PathBuf {
        PathBuf::from("/root/project")
    }

    /// A `seen` set holding the given absolute paths.
    fn seen(paths: &[&str]) -> HashSet<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn force_always_rescans() {
        // Force (BufFilePost / BufDelete) short-circuits everything: even with
        // no paths at all, the rescan must run.
        assert!(
            needs_rescan(true, false, &[], &root(), &seen(&[])),
            "force must rescan even with an empty path list"
        );
        // …and a force with a path that would otherwise be skipped (already
        // seen) still rescans.
        assert!(
            needs_rescan(
                true,
                false,
                &[PathBuf::from("/root/project/known.md")],
                &root(),
                &seen(&["/root/project/known.md"]),
            ),
            "force must rescan even when every path is already seen"
        );
    }

    #[test]
    fn new_path_under_root_rescans() {
        assert!(
            needs_rescan(
                false,
                false,
                &[PathBuf::from("/root/project/fresh.md")],
                &root(),
                &seen(&["/root/project/known.md"]),
            ),
            "a path under the root and absent from `seen` must trigger a rescan"
        );
    }

    #[test]
    fn already_seen_path_skips() {
        assert!(
            !needs_rescan(
                false,
                false,
                &[PathBuf::from("/root/project/known.md")],
                &root(),
                &seen(&["/root/project/known.md"]),
            ),
            "a `:w` of an already-listed file must NOT trigger a rescan"
        );
    }

    #[test]
    fn path_outside_root_skips() {
        assert!(
            !needs_rescan(
                false,
                false,
                &[PathBuf::from("/elsewhere/other.md")],
                &root(),
                &seen(&[]),
            ),
            "a path outside the session root must NOT trigger a rescan"
        );
    }

    #[test]
    fn empty_paths_without_force_skips() {
        assert!(
            !needs_rescan(false, false, &[], &root(), &seen(&[])),
            "no force and no paths must NOT trigger a rescan"
        );
    }

    #[test]
    fn any_new_under_root_path_in_a_batch_rescans() {
        // A batch mixing a seen path, an out-of-root path and one new under-root path still
        // rescans: any qualifying path is enough.
        assert!(
            needs_rescan(
                false,
                false,
                &[
                    PathBuf::from("/root/project/known.md"),
                    PathBuf::from("/elsewhere/other.md"),
                    PathBuf::from("/root/project/sub/fresh.md"),
                ],
                &root(),
                &seen(&["/root/project/known.md"]),
            ),
            "one new under-root path in a batch must be enough to rescan"
        );
    }

    #[test]
    fn truncated_listing_skips_an_unlisted_path() {
        assert!(
            !needs_rescan(
                false,
                true,
                &[PathBuf::from("/root/project/fresh.md")],
                &root(),
                &seen(&["/root/project/known.md"]),
            ),
            "an unlisted path must NOT rescan a truncated listing, which lacks files by design"
        );
    }

    #[test]
    fn truncated_listing_rescans_on_force() {
        assert!(
            needs_rescan(true, true, &[], &root(), &seen(&[])),
            "a forced event must rescan a truncated listing"
        );
    }
}

// Unit tests for [`Pending::due`]: the trailing edge of a burst, capped at the max wait after
// its first event.
#[cfg(test)]
mod debounce_tests {
    use super::*;

    #[test]
    fn due_waits_for_the_burst_to_go_quiet() {
        let t0 = Instant::now();
        let pending = Pending {
            first: Some(t0),
            last: Some(t0 + Duration::from_millis(300)),
            ..Pending::default()
        };
        assert_eq!(
            pending.due(Duration::from_millis(200), Duration::from_secs(2)),
            Some(t0 + Duration::from_millis(500)),
            "the decision must wait a debounce window past the latest event"
        );
    }

    #[test]
    fn due_is_capped_at_the_max_wait() {
        let t0 = Instant::now();
        let pending = Pending {
            first: Some(t0),
            last: Some(t0 + Duration::from_millis(1900)),
            ..Pending::default()
        };
        assert_eq!(
            pending.due(Duration::from_millis(200), Duration::from_secs(2)),
            Some(t0 + Duration::from_secs(2)),
            "a burst that never goes quiet must be decided at the max wait after its first event"
        );
    }
}

// Unit tests for [`append_batch`]'s maintenance of [`FileSearchState::seen`].
#[cfg(test)]
mod append_batch_seen_tests {
    use super::*;

    #[test]
    fn append_batch_folds_paths_into_seen() {
        // `seen` must hold every streamed path, not just the MRU seed, or a `:w` of a
        // walk-discovered file would trigger a spurious rescan.
        let state = Arc::new(RwLock::new(FileSearchState::seeded(Vec::new())));
        let path = PathBuf::from("/root/project/discovered.md");
        let mut batch = vec![FileEntry {
            path: path.clone(),
            display: String::from("discovered.md"),
        }];

        append_batch(
            &state,
            &mut batch,
            &mut TreeIndex::default(),
            false,
            false,
            None,
        );

        let guard = state.read();
        assert!(
            guard.seen.contains(&path),
            "a streamed entry's path must be a member of `seen` after append_batch"
        );
    }
}

// Unit tests for the watcher's event judgement: [`WatchFilter`] against the walk, the force
// mapping, and the outermost-root rule.
#[cfg(test)]
mod watch_tests {
    use super::*;
    use notify::event::{AccessKind, AccessMode, DataChange, MetadataKind, RenameMode};

    /// Writes `contents` to `root/rel`, creating parent directories.
    fn put(root: &Path, rel: &str, contents: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    /// Every file under `dir`, found with `std::fs` alone.
    fn all_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                all_files(&path, out);
            } else {
                out.push(path);
            }
        }
    }

    #[test]
    fn watch_filter_admits_exactly_what_the_walk_lists() {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        put(&root, ".gitignore", "*.log\n!keep.log\nbuild/\n");
        put(&root, "sub/.gitignore", "local.md\n");
        put(&root, ".git/info/exclude", "excluded.md\n");
        for rel in [
            "a.md",
            "x.log",
            "keep.log",
            "build/out.o",
            "build/deep/y.md",
            "sub/b.md",
            "sub/local.md",
            "sub/z.log",
            "excluded.md",
            "d1/d2/f.md",
            "d1/d2/d3/deep.md",
            "skipme/s.md",
            ".wolf/c.json",
            ".git/HEAD",
        ] {
            put(&root, rel, "x");
        }
        let bounds = SearchBounds {
            max_entries: usize::MAX,
            budget: Duration::from_secs(60),
            max_depth: 3,
            skip_dirs: HashSet::from([root.join("skipme")]),
            flush: TRAVERSAL_FLUSH_DEFAULT,
        };

        let mut listed = HashSet::new();
        let mut seen = HashSet::new();
        walk_files(
            &root,
            &bounds,
            &AtomicBool::new(false),
            &mut seen,
            |e, _| {
                listed.insert(e.path);
            },
        );
        let mut files = Vec::new();
        all_files(&root, &mut files);
        assert!(
            listed.contains(&root.join("d1/d2/f.md")) && !listed.contains(&root.join("sub/z.log")),
            "the fixture must exercise the depth cap and the ancestor chain: {listed:?}"
        );

        let mut filter = WatchFilter::new(root.clone(), &bounds);
        let verdicts: Vec<(PathBuf, bool)> = files
            .iter()
            .map(|f| (f.clone(), filter.admits(f, false)))
            .collect();
        for (file, admitted) in &verdicts {
            assert_eq!(
                *admitted,
                listed.contains(file),
                "filter and walk disagree on {}",
                file.display()
            );
        }

        // A removal is judged by name, so deleting a file leaves its verdict as it was.
        std::fs::remove_file(root.join("a.md")).unwrap();
        std::fs::remove_file(root.join("x.log")).unwrap();
        for (file, admitted) in &verdicts {
            assert_eq!(
                filter.admits(file, false),
                *admitted,
                "verdict on {} changed after the removals",
                file.display()
            );
        }
    }

    #[test]
    fn event_force_maps_each_kind() {
        assert_eq!(event_force(&EventKind::Remove(RemoveKind::Any)), Some(true));
        assert_eq!(
            event_force(&EventKind::Modify(ModifyKind::Name(RenameMode::Any))),
            Some(true)
        );
        assert_eq!(
            event_force(&EventKind::Create(CreateKind::File)),
            Some(false)
        );
        assert_eq!(
            event_force(&EventKind::Modify(ModifyKind::Data(DataChange::Content))),
            Some(false)
        );
        assert_eq!(
            event_force(&EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any))),
            Some(false)
        );
        assert_eq!(
            event_force(&EventKind::Access(AccessKind::Close(AccessMode::Write))),
            None
        );
    }

    #[test]
    fn effective_roots_keeps_outermost() {
        let roots: Vec<PathBuf> = ["/a", "/a/b", "/ab", "/c"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let expected: HashSet<PathBuf> = ["/a", "/ab", "/c"].iter().map(PathBuf::from).collect();
        assert_eq!(effective_roots(&roots), expected);
    }

    #[test]
    fn own_overflow_ends_at_its_grace_off_macos() {
        let ended = Instant::now();
        let off_macos = cfg!(not(target_os = "macos"));
        assert_eq!(own_overflow(ended, ended), off_macos);
        assert_eq!(own_overflow(ended + OWN_OVERFLOW_GRACE, ended), off_macos);
        assert!(!own_overflow(
            ended + OWN_OVERFLOW_GRACE + Duration::from_millis(1),
            ended
        ));
    }
}

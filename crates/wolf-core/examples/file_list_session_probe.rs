//! Times a file search of a large git repository through a session server in a process of its
//! own, as `wolf internal-server` runs one: to `complete`, and through a forced re-list, with
//! keystroke latency and memory. A person's timed run, like `file_list_probe`; no gate runs it:
//!
//! ```text
//! cargo run --release -q -p wolf-core --example file_list_session_probe -- <dir> [packages]   # Linux
//! bazel run -c opt //crates/wolf-core:file_list_session_probe -- <dir> [packages]              # macOS
//! ```
//!
//! `<dir>` is the top of a git working tree, given as an absolute path under `bazel run`. When it
//! is missing it is made a repository first, with `file_list_probe`'s layout ([`generate`]) and
//! `[packages]` `packages/p<n>` directories, [`PACKAGES_DEFAULT`] when it is not given: 250 gives
//! `file_list_probe`'s 251,204 listable files, and 499 gives 500,204.
//!
//! An existing `<dir>` is left as it was, and the probe runs no `git` there. Each re-list is
//! triggered as a checkout triggers it: the modification time of the repository's index is set
//! [`INDEX_STEP`] earlier, its content untouched, and restored and checked once the server has
//! exited. A `<dir>` with no `.git` directory or `.git` file naming one exits `2`.
//!
//! The server is this binary re-executed with `--serve <dir>`, its own role and no person's: a
//! [`SessionDaemon`] whose state directory is the probe's temp directory, which is also both
//! processes' working directory, so its socket path is short enough. The probe connects a
//! [`SessionClient`] to it, starts one file search, and prints `key=value` figures, one line per
//! group:
//!
//! - `run`: the mirror's `entries` at `complete`, the canonical root's `root_bytes` and the size
//!   of a [`FileEntry`];
//! - `first_listing`: the milliseconds from `start_file_search` to the server's watch on the
//!   root going live, `none` when no watch went live, to the server's listing and to the client
//!   mirror's `complete`, the updates applied, the catch-up re-lists, each as its milliseconds and
//!   whether it swapped, and each process's peak RSS and search bytes;
//! - `rerank`: the milliseconds from the first trigger to the server's re-list start, to its end
//!   and to the client mirror's next update, and the bytes of the frames that sent only the ranks;
//! - `unchanged`: the milliseconds from the next trigger to the server's re-list start and to its
//!   end, and the frames it sent, which must be none;
//! - `relist`: the milliseconds from the trigger to the server's re-list start, to its swap and
//!   to the client mirror's next update, and from the swap to that update; the microseconds of the
//!   server's tree index in the re-list, and of the client's whole apply of its change and of its
//!   tree index there; the change's added and removed counts and its frames and their bytes, the
//!   mirror's entries once it applied it, and the extra bytes the server held while re-listing
//!   and while sending, and the client while receiving;
//! - `pause`: keystroke-to-flush latency, timed as `local_hop` times it, before the trigger and
//!   after it, and the keys over twice the median before;
//! - `structures`: the bytes and times of the entries, a `seen` set, the tree index and the frame
//!   of the list sent as one change, rebuilt in the client after the session ended;
//!   `rank_frame_bytes` is what the ranks add to that frame.
//!
//! Every `_bytes` figure outside `run` has a `_per_entry` figure, per `entries` for the first
//! listing and per the mirror's entries otherwise. Times read `CLOCK_MONOTONIC` in both
//! processes. Bytes are requested bytes, counted by a global allocator in both processes, whose
//! cost is in every time. One invocation is one run, since a process's peak RSS never falls.
//!
//! The probe opens its typing file, outside the repository, before the search starts, so the
//! first listing's recent-files seed holds it. It then records a listed file in the MRU store and
//! triggers a re-list, which lists the same files: it must not swap, and must send only the new
//! ranks, the `rerank` line. It triggers once more with nothing changed, which must send nothing,
//! the `unchanged` line. To force the measured swap it records a second file outside the
//! repository, which the seed adds to the list, and triggers again, moving the index's time a
//! further [`INDEX_STEP`]: the server must send that file alone, as one change. The server
//! reports its re-lists and its updates by core's `debug` events, and the client its applied
//! changes by its `file search update applied` event.
//!
//! `WOLF_STATE_DIR` is always pointed at the probe's temp directory; `WOLF_NVIM_BIN` and
//! `WOLF_TEST_INIT_LUA` are found as `local_hop`'s are and made absolute; and the server runs
//! without `WOLF_FS_WATCH`, `WOLF_FS_WATCH_WAIT_MS`, `WOLF_FS_WATCH_DELAY_MS`,
//! `WOLF_FS_WATCH_FED`, `WOLF_SEARCH_FLUSH_MS` and `WOLF_RESCAN_DEBOUNCE_MS`, so it watches with
//! the defaults. `git` runs with the developer's configuration shut out.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashSet;
use std::fmt;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, SystemTime};

use rmpv::Value;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};
use wolf_core::files::ListChange;
use wolf_core::session::protocol::{FileSearchUpdate, ServerMessage};
use wolf_core::session::{wire, SessionDaemon};
use wolf_core::{
    ClientOptions, CoreApi, CoreConfig, FileEntry, FileSearch, InputEvent, Key, KeyEvent, MruRanks,
    MruStore, ServerOptions, SessionClient, TreeIndex, WakeFn,
};

/// The directories at the top of the generated repository whose names begin with a period.
const DOTTED: [&str; 10] = [
    ".buildkite/pipeline",
    ".circleci",
    ".config/mise",
    ".github/workflows",
    ".devcontainer",
    ".husky",
    ".vscode",
    ".cargo",
    ".changeset",
    ".storybook",
];

/// The files each [`DOTTED`] directory holds, as `f0.yml` and on.
const PER_DOTTED: usize = 20;

/// The `packages/p<n>` directories when `[packages]` is not given, each holding
/// `src/m*/d*/f*.ts`, ten of each level.
const PACKAGES_DEFAULT: usize = 250;

/// The untracked `scratch/u<n>.md` files.
const UNTRACKED: usize = 1_000;

/// The ignored `build/out/o<n>.o` files.
const IGNORED_BUILD: usize = 2_000;

/// The ignored `logs/l<n>.log` files.
const IGNORED_LOGS: usize = 1_000;

/// How long the first listing may take to reach `complete` in both processes.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(600);

/// How long no re-list may run after the first listing before it counts as settled: past
/// `REPO_STATE_POLL` and the default rescan debounce.
const SETTLE: Duration = Duration::from_secs(3);

/// How long the first listing may take to settle.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(600);

/// How long the forced re-list, or the rank-only one, may take to reach the client.
const RELIST_TIMEOUT: Duration = Duration::from_secs(600);

/// The keys sent before timing starts.
const WARM_UP: usize = 50;

/// The keys timed before the trigger.
const PRE_KEYS: usize = 500;

/// How long keys go on being timed after the client applied the re-list.
const TAIL: Duration = Duration::from_secs(1);

/// How long one key's flush may take: the client's reader thread decodes and applies the re-list's
/// change while a key waits.
const KEY_TIMEOUT: Duration = Duration::from_secs(60);

/// How long the server may take to start, to answer, and to exit.
const CHILD_TIMEOUT: Duration = Duration::from_secs(30);

/// How much earlier than it was each trigger sets the index's modification time.
const INDEX_STEP: Duration = Duration::from_secs(1);

/// The grid width.
const COLS: u16 = 80;

/// The grid height.
const ROWS: u16 = 24;

/// The typing file's text, on its first line.
const LINE: &str = "session probe";

/// The first argument of the server's role.
const SERVE: &str = "--serve";

/// The target of core's file-search events.
const FILES_TARGET: &str = "wolf_core::files";

/// The target of the session server's search events.
const SEARCHES_TARGET: &str = "wolf_core::session::searches";

/// The requested bytes allocated and not yet freed.
static LIVE: AtomicUsize = AtomicUsize::new(0);

/// The most [`LIVE`] has been since it was last reset.
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// The system allocator, counting requested bytes into [`LIVE`] and [`PEAK`].
struct Counting;

/// Counts `n` more live bytes.
fn grow(n: usize) {
    let live = LIVE.fetch_add(n, Ordering::Relaxed) + n;
    PEAK.fetch_max(live, Ordering::Relaxed);
}

// SAFETY: every call is passed to `System` unchanged; the counts only observe it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            grow(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc_zeroed(layout);
        if !p.is_null() {
            grow(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = System.realloc(ptr, layout, new_size);
        if !p.is_null() {
            if new_size >= layout.size() {
                grow(new_size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Sets [`PEAK`] to [`LIVE`], and returns it.
fn reset_peak() -> usize {
    let live = LIVE.load(Ordering::Relaxed);
    PEAK.store(live, Ordering::Relaxed);
    live
}

/// `CLOCK_MONOTONIC` in nanoseconds, which both processes read alike.
fn now_ns() -> u64 {
    // SAFETY: `clock_gettime` writes only the `timespec` it is handed, which outlives the call.
    let ts = unsafe {
        let mut ts: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
        ts
    };
    u64::try_from(ts.tv_sec).unwrap_or(0) * 1_000_000_000 + u64::try_from(ts.tv_nsec).unwrap_or(0)
}

/// The nanoseconds from `from` to `to` in milliseconds, negative when `to` is earlier.
fn ms(from: u64, to: u64) -> f64 {
    (to as f64 - from as f64) / 1e6
}

/// The process's peak resident set in bytes. `ru_maxrss` is in bytes on macOS and KiB elsewhere.
fn peak_rss_bytes() -> u64 {
    // SAFETY: `getrusage` writes only the `rusage` it is handed, which outlives the call.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    u64::try_from(usage.ru_maxrss).unwrap_or(0) * unit
}

/// `bytes` in MiB.
fn mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// Prefers `WOLF_TEST_INIT_LUA`, set by the Bazel target, as `local_hop` does.
fn init_lua_path() -> PathBuf {
    if let Some(p) = env_path("WOLF_TEST_INIT_LUA") {
        return p;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("runtime")
        .join("nvim")
        .join("init.lua")
}

/// Reads a non-empty path from `var`, made absolute against the current directory.
fn env_path(var: &str) -> Option<PathBuf> {
    let raw = std::env::var_os(var).filter(|v| !v.is_empty())?;
    let path = PathBuf::from(raw);
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}

/// Runs `git` with `args` in `dir`, with the developer's configuration shut out, and exits on a
/// failure.
fn git_in(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Wolf Probe")
        .env("GIT_AUTHOR_EMAIL", "wolf-probe@example.invalid")
        .env("GIT_COMMITTER_NAME", "Wolf Probe")
        .env("GIT_COMMITTER_EMAIL", "wolf-probe@example.invalid")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .unwrap_or_else(|e| panic!("could not run git {args:?}: {e}"));
    assert!(status.success(), "git {args:?} exited with {status}");
}

/// Writes `text` to `path`, creating its parent directories.
fn put(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("failed to create a directory");
    }
    std::fs::write(path, text).expect("failed to write a file");
}

/// The files the git rule lists in a repository generated with `packages` packages.
fn listable(packages: usize) -> usize {
    DOTTED.len() * PER_DOTTED + 4 + packages * 1_000 + UNTRACKED
}

/// Makes `dir` a repository: the dotted directories, `.gitignore` and `packages/` committed, then
/// untracked `scratch/` and ignored `build/out/` and `logs/` written.
fn generate(dir: &Path, packages: usize) {
    std::fs::create_dir_all(dir).expect("failed to create the repository directory");
    for dotted in DOTTED {
        for n in 0..PER_DOTTED {
            put(&dir.join(dotted).join(format!("f{n}.yml")), "x\n");
        }
    }
    put(&dir.join(".buildkite/pipeline/README.md"), "x\n");
    put(&dir.join(".circleci/config.yml"), "x\n");
    put(&dir.join(".config/mise/.gitignore"), "*.tmp\n");
    put(&dir.join(".gitignore"), "*.log\n/build/\n");
    for p in 0..packages {
        for m in 0..10 {
            for d in 0..10 {
                let leaf = dir.join(format!("packages/p{p}/src/m{m}/d{d}"));
                std::fs::create_dir_all(&leaf).expect("failed to create a directory");
                for f in 0..10 {
                    std::fs::write(leaf.join(format!("f{f}.ts")), "x\n")
                        .expect("failed to write a file");
                }
            }
        }
    }
    git_in(dir, &["init", "-q", "-b", "main"]);
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "-q", "-m", "probe"]);
    for n in 0..UNTRACKED {
        put(&dir.join(format!("scratch/u{n}.md")), "x\n");
    }
    for n in 0..IGNORED_BUILD {
        put(&dir.join(format!("build/out/o{n}.o")), "x\n");
    }
    for n in 0..IGNORED_LOGS {
        put(&dir.join(format!("logs/l{n}.log")), "x\n");
    }
}

/// The index of the working tree at `dir`: `.git/index`, or `index` in the directory a `.git`
/// file's `gitdir:` line names, relative to `dir` when it is relative.
fn index_path(dir: &Path) -> Option<PathBuf> {
    let dot_git = dir.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git.join("index"));
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let named = text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim();
    Some(dir.join(named).join("index"))
}

// The server's role.

/// The fields of one event that the server reports.
#[derive(Default)]
struct Fields {
    /// The event's message.
    message: String,
    /// `swapped`, when the event has it.
    swapped: Option<bool>,
    /// `reranked`, when the event has it.
    reranked: Option<bool>,
    /// `removed`, when the event has it.
    removed: Option<u64>,
    /// `added`, when the event has it.
    added: Option<u64>,
    /// `frames`, when the event has it.
    frames: Option<u64>,
    /// `bytes`, when the event has it.
    bytes: Option<u64>,
    /// `tree_us`, when the event has it.
    tree_us: Option<u64>,
    /// `apply_us`, when the event has it.
    apply_us: Option<u64>,
    /// Every field, as `name=value`, for a warning.
    all: Vec<String>,
}

impl Visit for Fields {
    fn record_bool(&mut self, field: &Field, value: bool) {
        match field.name() {
            "swapped" => self.swapped = Some(value),
            "reranked" => self.reranked = Some(value),
            _ => {}
        }
        self.all.push(format!("{}={value}", field.name()));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        match field.name() {
            "removed" => self.removed = Some(value),
            "added" => self.added = Some(value),
            "frames" => self.frames = Some(value),
            "bytes" => self.bytes = Some(value),
            "tree_us" => self.tree_us = Some(value),
            "apply_us" => self.apply_us = Some(value),
            _ => {}
        }
        self.all.push(format!("{}={value}", field.name()));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.all.push(format!("{}={value:?}", field.name()));
        }
    }
}

/// The server's subscriber: a `mark` line on stdout for each of core's file-search and
/// served-search events the probe times, and any warning or error on stderr.
struct Marks;

impl Subscriber for Marks {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        *meta.level() <= Level::WARN
            || ([FILES_TARGET, SEARCHES_TARGET].contains(&meta.target())
                && *meta.level() <= Level::DEBUG)
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let ns = now_ns();
        let mut fields = Fields::default();
        event.record(&mut fields);
        let meta = event.metadata();
        if *meta.level() <= Level::WARN {
            eprintln!(
                "server {} {}: {} {}",
                meta.level(),
                meta.target(),
                fields.message,
                fields.all.join(" ")
            );
            return;
        }
        match fields.message.as_str() {
            "fs watch live" => println!("mark watch-live {ns}"),
            "file search listed" => println!("mark listed {ns}"),
            "rescanning file search" => println!("mark relist-start {ns}"),
            "file search relisted" => {
                let live = LIVE.load(Ordering::Relaxed);
                let peak = PEAK.load(Ordering::Relaxed);
                let swapped = fields.swapped.unwrap_or(false);
                let reranked = fields.reranked.unwrap_or(false);
                let removed = fields.removed.unwrap_or(0);
                let added = fields.added.unwrap_or(0);
                let tree_us = fields.tree_us.unwrap_or(0);
                println!(
                    "mark relisted {ns} swapped={swapped} reranked={reranked} removed={removed} \
                     added={added} tree_us={tree_us} live={live} peak={peak}"
                );
                reset_peak();
            }
            "file search update sent" => println!(
                "mark sent {ns} frames={} bytes={} added={} removed={}",
                fields.frames.unwrap_or(0),
                fields.bytes.unwrap_or(0),
                fields.added.unwrap_or(0),
                fields.removed.unwrap_or(0)
            ),
            _ => {}
        }
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// Answers the parent's `mem` and `peak` lines on stdin, and exits the process at its end.
fn answer_stdin() {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        match line.trim() {
            "mem" => println!(
                "mem live={} peak={} rss={}",
                LIVE.load(Ordering::Relaxed),
                PEAK.load(Ordering::Relaxed),
                peak_rss_bytes()
            ),
            "peak" => println!("peak live={}", reset_peak()),
            other => eprintln!("server: an unknown line {other:?}"),
        }
    }
    std::process::exit(0);
}

/// Serves the session of a core in `dir` on a socket under the working directory, until the
/// session ends or stdin does.
fn serve(dir: PathBuf) -> ! {
    if let Err(e) = tracing::subscriber::set_global_default(Marks) {
        eprintln!("server: the subscriber did not install: {e}");
        std::process::exit(1);
    }
    let cfg = CoreConfig {
        init_lua: init_lua_path(),
        cols: COLS,
        rows: ROWS,
        cwd: dir,
        terminfo_dir: None,
    };
    let daemon = match SessionDaemon::start(Path::new("."), cfg, ServerOptions::default()) {
        Ok(daemon) => daemon,
        Err(e) => {
            eprintln!("server: the daemon did not start: {e}");
            std::process::exit(1);
        }
    };
    println!("ready {}", daemon.socket().display());
    std::thread::spawn(answer_stdin);
    let clean = daemon.run();
    let _ = std::io::stdout().flush();
    std::process::exit(i32::from(!clean));
}

// The probe's role.

/// One of the server's `mark` lines.
#[derive(Clone, Copy, Debug)]
enum Mark {
    /// The watch on the root went live.
    WatchLive(u64),
    /// The first listing completed.
    Listed(u64),
    /// A re-list started.
    RelistStart(u64),
    /// A re-list ended.
    Relisted {
        /// When.
        ns: u64,
        /// Whether it swapped the list.
        swapped: bool,
        /// Whether it replaced only the ranks.
        reranked: bool,
        /// The positions its change removed.
        removed: u64,
        /// The entries its change added.
        added: u64,
        /// The microseconds its tree index took.
        tree_us: u64,
        /// The server's live bytes then.
        live: u64,
        /// The server's peak bytes since its last reset.
        peak: u64,
    },
    /// The server sent an update.
    Sent(Sent),
}

/// An update the server sent, as its `sent` mark reports it.
#[derive(Clone, Copy, Debug)]
struct Sent {
    /// When.
    ns: u64,
    /// The frames it pushed.
    frames: u64,
    /// Their bytes, length prefixes included.
    bytes: u64,
    /// The entries their changes add.
    added: u64,
    /// The positions their changes remove.
    removed: u64,
}

/// The marks and the mirror's updates after `from`, each as its kind and its milliseconds from
/// `zero`, in order: what a failed step reports.
fn timeline(seen: &Seen, from: u64, zero: u64) -> String {
    let mut events: Vec<(u64, String)> = seen
        .marks
        .iter()
        .map(|m| match *m {
            Mark::WatchLive(ns) => (ns, "watch-live".to_owned()),
            Mark::Listed(ns) => (ns, "listed".to_owned()),
            Mark::RelistStart(ns) => (ns, "relist-start".to_owned()),
            Mark::Relisted {
                ns,
                swapped,
                reranked,
                removed,
                added,
                ..
            } => (
                ns,
                format!("relisted(swapped={swapped},reranked={reranked},-{removed},+{added})"),
            ),
            Mark::Sent(sent) => (
                sent.ns,
                format!("sent(-{},+{},{}B)", sent.removed, sent.added, sent.bytes),
            ),
        })
        .chain(
            seen.applied
                .iter()
                .map(|a| (a.ns, format!("applied({})", a.entries))),
        )
        .filter(|(ns, _)| *ns > from)
        .collect();
    events.sort_by_key(|(ns, _)| *ns);
    events
        .iter()
        .map(|(ns, kind)| format!("{kind}@{:.0}", ms(zero, *ns)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first update the server sent after `after`.
fn sent_after(seen: &Seen, after: u64) -> Option<Sent> {
    seen.marks.iter().find_map(|m| match *m {
        Mark::Sent(sent) if sent.ns > after => Some(sent),
        _ => None,
    })
}

/// One update the client's mirror applied, as the search wake read it.
#[derive(Clone, Copy, Debug)]
struct Applied {
    /// When the wake fired.
    ns: u64,
    /// The mirror's entries.
    entries: usize,
    /// The mirror's `complete`.
    complete: bool,
}

/// What the server's stdout and the client's search wake report, which the probe waits on.
#[derive(Default)]
struct Seen {
    /// The server's marks, in order.
    marks: Vec<Mark>,
    /// The client mirror's updates, in order.
    applied: Vec<Applied>,
    /// The client's `file search update applied` events, in order.
    client_applies: Vec<ClientApply>,
    /// Whether the server's stdout ended.
    gone: bool,
}

/// [`Seen`] and the condition its writers signal.
type Shared = Arc<(Mutex<Seen>, Condvar)>;

/// An update that changed the client mirror's list, as its `file search update applied` event
/// reports it.
#[derive(Clone, Copy, Debug)]
struct ClientApply {
    /// When.
    ns: u64,
    /// The microseconds of the whole apply.
    apply_us: u64,
    /// The microseconds its tree index took.
    tree_us: u64,
}

/// The probe's subscriber: records each `file search update applied` event of the client into
/// [`Seen`], and prints any warning or error on stderr, as [`Marks`] does the server's.
struct ClientMarks(Shared);

impl Subscriber for ClientMarks {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        *meta.level() <= Level::WARN
            || (meta.target() == SEARCHES_TARGET && *meta.level() <= Level::DEBUG)
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let ns = now_ns();
        let mut fields = Fields::default();
        event.record(&mut fields);
        let meta = event.metadata();
        if *meta.level() <= Level::WARN {
            eprintln!(
                "probe {} {}: {} {}",
                meta.level(),
                meta.target(),
                fields.message,
                fields.all.join(" ")
            );
            return;
        }
        if fields.message == "file search update applied" {
            self.0 .0.lock().unwrap().client_applies.push(ClientApply {
                ns,
                apply_us: fields.apply_us.unwrap_or(0),
                tree_us: fields.tree_us.unwrap_or(0),
            });
            self.0 .1.notify_all();
        }
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// The value of `key=` among `line`'s words.
fn field(line: &str, key: &str) -> Option<u64> {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix(key)?.strip_prefix('='))
        .and_then(|v| v.parse().ok())
}

/// `line` as a mark, when it is one.
fn parse_mark(line: &str) -> Option<Mark> {
    let mut words = line.split_whitespace();
    if words.next() != Some("mark") {
        return None;
    }
    let kind = words.next()?;
    let ns: u64 = words.next()?.parse().ok()?;
    match kind {
        "watch-live" => Some(Mark::WatchLive(ns)),
        "listed" => Some(Mark::Listed(ns)),
        "relist-start" => Some(Mark::RelistStart(ns)),
        "relisted" => Some(Mark::Relisted {
            ns,
            swapped: line.contains("swapped=true"),
            reranked: line.contains("reranked=true"),
            removed: field(line, "removed")?,
            added: field(line, "added")?,
            tree_us: field(line, "tree_us")?,
            live: field(line, "live")?,
            peak: field(line, "peak")?,
        }),
        "sent" => Some(Mark::Sent(Sent {
            ns,
            frames: field(line, "frames")?,
            bytes: field(line, "bytes")?,
            added: field(line, "added")?,
            removed: field(line, "removed")?,
        })),
        _ => None,
    }
}

/// The server's process, its stdin, and the replies its stdout carries.
struct Server {
    /// The process.
    child: Child,
    /// Its stdin, until closed.
    stdin: Option<ChildStdin>,
    /// Its stdout's lines but the marks.
    replies: Receiver<String>,
}

impl Server {
    /// Starts the server for `dir`, with its stdout's marks going to `shared`, and returns it and
    /// its socket once it is ready.
    fn start(dir: &Path, init_lua: &Path, shared: &Shared) -> Result<(Self, PathBuf), String> {
        let exe = std::env::current_exe().map_err(|e| format!("no path to this binary: {e}"))?;
        let mut child = Command::new(exe)
            .arg(SERVE)
            .arg(dir)
            .env("WOLF_TEST_INIT_LUA", init_lua)
            .env_remove("WOLF_FS_WATCH")
            .env_remove("WOLF_FS_WATCH_WAIT_MS")
            .env_remove("WOLF_FS_WATCH_DELAY_MS")
            .env_remove("WOLF_FS_WATCH_FED")
            .env_remove("WOLF_SEARCH_FLUSH_MS")
            .env_remove("WOLF_RESCAN_DEBOUNCE_MS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("the server did not spawn: {e}"))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or("the server has no stdout")?;
        let (tx, replies) = mpsc::channel();
        let shared = Arc::clone(shared);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Some(mark) = parse_mark(&line) {
                    shared.0.lock().unwrap().marks.push(mark);
                    shared.1.notify_all();
                } else if line.starts_with("mark ") {
                    eprintln!("probe: an unreadable mark {line:?}");
                } else {
                    let _ = tx.send(line);
                }
            }
            shared.0.lock().unwrap().gone = true;
            shared.1.notify_all();
        });
        let server = Self {
            child,
            stdin,
            replies,
        };
        let ready = server.reply("ready")?;
        Ok((server, PathBuf::from(ready.trim_start_matches("ready "))))
    }

    /// The next reply, which must start with `word`.
    fn reply(&self, word: &str) -> Result<String, String> {
        let line = self
            .replies
            .recv_timeout(CHILD_TIMEOUT)
            .map_err(|_| format!("the server sent no `{word}` within {CHILD_TIMEOUT:?}"))?;
        if line.split_whitespace().next() == Some(word) {
            Ok(line)
        } else {
            Err(format!("the server answered {line:?}, not `{word}`"))
        }
    }

    /// Sends `line` and returns the reply.
    fn ask(&mut self, line: &str) -> Result<String, String> {
        let stdin = self.stdin.as_mut().ok_or("the server's stdin is closed")?;
        writeln!(stdin, "{line}").map_err(|e| format!("could not write to the server: {e}"))?;
        self.reply(line)
    }

    /// The server's `mem` figures: live bytes, peak bytes, and peak RSS bytes.
    fn mem(&mut self) -> Result<(u64, u64, u64), String> {
        let line = self.ask("mem")?;
        let get = |key| field(&line, key).ok_or_else(|| format!("no {key} in {line:?}"));
        Ok((get("live")?, get("peak")?, get("rss")?))
    }

    /// Sets the server's peak to its live bytes, and returns them.
    fn reset_peak(&mut self) -> Result<u64, String> {
        let line = self.ask("peak")?;
        field(&line, "live").ok_or_else(|| format!("no live in {line:?}"))
    }

    /// Waits up to [`CHILD_TIMEOUT`] for the server to exit, closing its stdin, then kills it.
    /// Returns whether it exited by itself.
    fn finish(&mut self) -> bool {
        drop(self.stdin.take());
        let deadline = now_ns() + nanos(CHILD_TIMEOUT);
        while now_ns() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        false
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.finish();
    }
}

/// `d` in nanoseconds.
fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

/// The index's modification time, moved by each trigger and put back on the drop.
struct IndexTime {
    /// The index.
    path: PathBuf,
    /// Its modification time before the trigger.
    original: SystemTime,
    /// Whether it has been put back.
    restored: bool,
}

impl IndexTime {
    /// Sets the index at `path` [`INDEX_STEP`] earlier than it was, leaving its content alone.
    fn trigger(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::options()
            .write(true)
            .open(path)
            .map_err(|e| format!("could not open {}: {e}", path.display()))?;
        let original = file
            .metadata()
            .and_then(|m| m.modified())
            .map_err(|e| format!("no modification time on {}: {e}", path.display()))?;
        let earlier = original
            .checked_sub(INDEX_STEP)
            .ok_or("the index's time is too early to move")?;
        file.set_modified(earlier)
            .map_err(|e| format!("could not set the time of {}: {e}", path.display()))?;
        Ok(Self {
            path: path.to_path_buf(),
            original,
            restored: false,
        })
    }

    /// Moves the index at `path` [`INDEX_STEP`] earlier than it is: by [`IndexTime::trigger`] the
    /// first time, and further each time after.
    fn step(moved: &mut Option<Self>, path: &Path) -> Result<(), String> {
        let Some(time) = moved else {
            *moved = Some(Self::trigger(path)?);
            return Ok(());
        };
        let file = std::fs::File::options()
            .write(true)
            .open(&time.path)
            .map_err(|e| format!("could not open {}: {e}", time.path.display()))?;
        let current = file
            .metadata()
            .and_then(|m| m.modified())
            .map_err(|e| format!("no modification time on {}: {e}", time.path.display()))?;
        let earlier = current
            .checked_sub(INDEX_STEP)
            .ok_or("the index's time is too early to move")?;
        file.set_modified(earlier)
            .map_err(|e| format!("could not set the time of {}: {e}", time.path.display()))
    }

    /// Puts the time back, and checks it reads back as it was.
    fn restore(&mut self) -> Result<(), String> {
        let file = std::fs::File::options()
            .write(true)
            .open(&self.path)
            .map_err(|e| format!("could not open {}: {e}", self.path.display()))?;
        file.set_modified(self.original)
            .map_err(|e| format!("could not set the time of {}: {e}", self.path.display()))?;
        self.restored = true;
        let now = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .map_err(|e| format!("no modification time on {}: {e}", self.path.display()))?;
        if now == self.original {
            Ok(())
        } else {
            Err(format!(
                "{} reads back {now:?}, not {:?}",
                self.path.display(),
                self.original
            ))
        }
    }
}

impl Drop for IndexTime {
    fn drop(&mut self) {
        if !self.restored {
            if let Err(e) = self.restore() {
                eprintln!("probe: the index's time was not restored: {e}");
            }
        }
    }
}

/// A plain key press of `key`.
fn key(key: Key) -> InputEvent {
    InputEvent::Key(KeyEvent {
        key,
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    })
}

/// The text of row 0 of `client`'s active grid.
fn row0(client: &SessionClient) -> String {
    client.read_snapshot().active_grid().row_text(0)
}

/// Waits on `rx` until `done` holds for `client`, for at most `timeout`.
fn wait_flush(
    client: &SessionClient,
    rx: &Receiver<()>,
    timeout: Duration,
    what: &str,
    done: impl Fn(&SessionClient) -> bool,
) -> Result<u64, String> {
    let deadline = now_ns() + nanos(timeout);
    loop {
        if done(client) {
            return Ok(now_ns());
        }
        let left = Duration::from_nanos(deadline.saturating_sub(now_ns()));
        if rx.recv_timeout(left).is_err() {
            return Err(format!("timed out after {timeout:?} waiting for {what}"));
        }
    }
}

/// One timed key: when it was sent and when its effect showed.
#[derive(Clone, Copy)]
struct Timed {
    /// When `send_input` was called.
    sent: u64,
    /// When row 0 showed the key's effect.
    shown: u64,
}

impl Timed {
    /// The key's latency in nanoseconds.
    fn latency(self) -> u64 {
        self.shown - self.sent
    }
}

/// Types into `client`'s insert-mode line, alternating a character and a backspace.
struct Typist<'a> {
    /// The client.
    client: &'a SessionClient,
    /// The receiver its wake signals.
    rx: &'a Receiver<()>,
    /// The keys sent.
    sent: usize,
}

impl Typist<'_> {
    /// Sends the next key, and returns when it was sent and when it showed.
    fn key(&mut self) -> Result<Timed, String> {
        let typed = if self.sent.is_multiple_of(2) {
            Key::Char('x')
        } else {
            Key::Backspace
        };
        self.sent += 1;
        let before = row0(self.client);
        while self.rx.try_recv().is_ok() {}
        let sent = now_ns();
        self.client.send_input(key(typed));
        let shown = wait_flush(self.client, self.rx, KEY_TIMEOUT, "a key's effect", |c| {
            row0(c) != before
        })?;
        Ok(Timed { sent, shown })
    }
}

/// A temp Markdown file holding [`LINE`], in a temp directory.
fn temp_file() -> Result<(tempfile::TempDir, PathBuf), String> {
    let dir = tempfile::tempdir().map_err(|e| format!("no temp dir: {e}"))?;
    let file = dir.path().join("typing.md");
    std::fs::write(&file, format!("{LINE}\n")).map_err(|e| format!("no typing file: {e}"))?;
    let file = std::fs::canonicalize(&file).map_err(|e| format!("no typing file: {e}"))?;
    Ok((dir, file))
}

/// Polls `client`'s recent files until they list `path`, for at most [`CHILD_TIMEOUT`]: the
/// server records an open after the flush that shows it.
fn wait_recent(client: &SessionClient, path: &Path) -> Result<(), String> {
    let deadline = now_ns() + nanos(CHILD_TIMEOUT);
    while now_ns() < deadline {
        if client.mru_recent().iter().any(|e| e.path == path) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(format!(
        "{} was not among the recent files within {CHILD_TIMEOUT:?}",
        path.display()
    ))
}

/// Waits on `shared` until `done` holds of it or `timeout` passes, then returns `done`'s value.
fn wait_seen<T>(
    shared: &Shared,
    timeout: Duration,
    mut done: impl FnMut(&Seen) -> Option<T>,
) -> Option<T> {
    let deadline = now_ns() + nanos(timeout);
    let mut seen = shared.0.lock().unwrap();
    loop {
        if let Some(value) = done(&seen) {
            return Some(value);
        }
        let left = deadline.saturating_sub(now_ns());
        if left == 0 || seen.gone {
            return None;
        }
        seen = shared
            .1
            .wait_timeout(
                seen,
                Duration::from_nanos(left).min(Duration::from_millis(100)),
            )
            .unwrap()
            .0;
    }
}

/// A line of `key=value` figures.
struct Line(String);

impl Line {
    /// A line of group `name`.
    fn new(name: &str) -> Self {
        Self(name.to_owned())
    }

    /// Adds `key=value`.
    fn put(&mut self, key: &str, value: impl fmt::Display) {
        self.0.push_str(&format!(" {key}={value}"));
    }

    /// Adds `key=` milliseconds.
    fn ms(&mut self, key: &str, value: f64) {
        self.put(key, format!("{value:.1}"));
    }

    /// Adds `key=bytes` and `key_per_entry=`, `bytes` over `entries`.
    fn bytes(&mut self, key: &str, bytes: i64, entries: usize) {
        self.put(key, bytes);
        let per = bytes as f64 / entries.max(1) as f64;
        self.put(&format!("{key}_per_entry"), format!("{per:.1}"));
    }
}

/// `b` minus `a`, as a signed figure.
fn delta(a: u64, b: u64) -> i64 {
    i64::try_from(b).unwrap_or(i64::MAX) - i64::try_from(a).unwrap_or(i64::MAX)
}

/// [`LIVE`] as a `u64`.
fn live() -> u64 {
    LIVE.load(Ordering::Relaxed) as u64
}

/// The median of `values`, which it sorts.
fn median(values: &mut [u64]) -> u64 {
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}

/// The client's search, which its wake waits for, since an update can come before
/// `start_file_search` returns.
type Slot = Arc<(Mutex<Option<Weak<FileSearch>>>, Condvar)>;

/// The search in `slot`, once it is there, for at most [`CHILD_TIMEOUT`].
fn search_in(slot: &Slot) -> Option<Arc<FileSearch>> {
    let held = slot.0.lock().unwrap();
    let (held, _) = slot
        .1
        .wait_timeout_while(held, CHILD_TIMEOUT, |s| s.is_none())
        .unwrap();
    held.as_ref().and_then(Weak::upgrade)
}

/// Waits until no re-list started after `from` is running and none has ended for [`SETTLE`]
/// since `last`, and returns those re-lists, each as its milliseconds and whether it swapped.
fn settle(shared: &Shared, from: u64, last: u64) -> Option<Vec<(f64, bool)>> {
    wait_seen(shared, SETTLE_TIMEOUT, |seen| {
        let mut start = None;
        let mut last = last;
        let mut relists = Vec::new();
        for mark in &seen.marks {
            match *mark {
                Mark::RelistStart(ns) if ns > from => start = Some(ns),
                Mark::Relisted { ns, swapped, .. } if ns > from => {
                    relists.push((ms(start.unwrap_or(ns), ns), swapped));
                    start = None;
                    last = last.max(ns);
                }
                _ => {}
            }
        }
        (start.is_none() && now_ns() >= last + nanos(SETTLE)).then_some(relists)
    })
}

/// Step 8: records the listed file `last` in the MRU store, triggers a re-list, which lists the
/// same files, and waits for it to reach the client and settle. Fails unless it replaced only the
/// ranks, changed no entry, sent an update that carries no entry, and the mirror ranks `last`
/// first. Prints the `rerank` line.
fn rerank(
    setup: &Setup,
    shared: &Shared,
    file_search: &FileSearch,
    last: &Path,
    moved: &mut Option<IndexTime>,
) -> Result<(), String> {
    MruStore::open(&std::env::current_dir().map_err(|e| format!("step 8: {e}"))?)
        .record(&setup.dir, last);
    let trigger = now_ns();
    IndexTime::step(moved, &setup.index).map_err(|e| format!("step 8: {e}"))?;
    let found = wait_seen(shared, RELIST_TIMEOUT, |seen| {
        let start = seen.marks.iter().find_map(|m| match m {
            Mark::RelistStart(ns) if *ns > trigger => Some(*ns),
            _ => None,
        })?;
        let end = seen.marks.iter().find_map(|m| match *m {
            Mark::Relisted { ns, .. } if ns > start => Some(*m),
            _ => None,
        })?;
        let Mark::Relisted { ns: end_ns, .. } = end else {
            return None;
        };
        let sent = sent_after(seen, end_ns)?;
        let applied = seen.applied.iter().find(|a| a.ns > end_ns).copied()?;
        Some((start, end, sent, applied))
    });
    let Some((
        start,
        Mark::Relisted {
            ns: end,
            swapped,
            reranked,
            removed,
            added,
            ..
        },
        sent,
        applied,
    )) = found
    else {
        return Err(format!(
            "step 8: no re-list reached the client within {RELIST_TIMEOUT:?} of the trigger"
        ));
    };
    if swapped || !reranked || removed != 0 || added != 0 {
        return Err(format!(
            "step 8: the rank-only re-list had swapped={swapped} reranked={reranked} \
             removed={removed} added={added}"
        ));
    }
    if sent.added != 0 || sent.removed != 0 {
        return Err(format!(
            "step 8: the rank-only update carried added={} removed={}",
            sent.added, sent.removed
        ));
    }
    settle(shared, trigger, applied.ns).ok_or(format!(
        "step 8: the rank-only re-list did not settle within {SETTLE_TIMEOUT:?}"
    ))?;

    {
        let view = file_search.read();
        let at = view.entries.iter().position(|e| e.path == last);
        if at.and_then(|at| view.ranks.get(at)) != Some(0) {
            return Err(format!(
                "step 8: the mirror does not rank {} first",
                last.display()
            ));
        }
    }

    let mut line = Line::new("rerank");
    line.ms("rerank_start_ms", ms(trigger, start));
    line.ms("rerank_end_ms", ms(trigger, end));
    line.ms("rerank_client_ms", ms(trigger, applied.ns));
    line.put("rerank_frame_bytes", sent.bytes);
    println!("{}", line.0);
    Ok(())
}

/// Step 9: triggers a re-list with nothing changed, and waits for it to end and [`SETTLE`] more.
/// Fails unless it neither swapped nor re-ranked, its change is empty, and neither a `sent` mark
/// nor a mirror update came after the trigger. Prints the `unchanged` line.
fn unchanged(setup: &Setup, shared: &Shared, moved: &mut Option<IndexTime>) -> Result<(), String> {
    let trigger = now_ns();
    IndexTime::step(moved, &setup.index).map_err(|e| format!("step 9: {e}"))?;
    let found = wait_seen(shared, RELIST_TIMEOUT, |seen| {
        let start = seen.marks.iter().find_map(|m| match m {
            Mark::RelistStart(ns) if *ns > trigger => Some(*ns),
            _ => None,
        })?;
        let end = seen.marks.iter().find_map(|m| match *m {
            Mark::Relisted { ns, .. } if ns > start => Some(*m),
            _ => None,
        })?;
        let Mark::Relisted { ns: end_ns, .. } = end else {
            return None;
        };
        (now_ns() >= end_ns + nanos(SETTLE)).then_some((start, end))
    });
    let Some((
        start,
        Mark::Relisted {
            ns: end,
            swapped,
            reranked,
            removed,
            added,
            ..
        },
    )) = found
    else {
        return Err(format!(
            "step 9: no re-list ended within {RELIST_TIMEOUT:?} of the trigger"
        ));
    };
    if swapped || reranked || removed != 0 || added != 0 {
        return Err(format!(
            "step 9: the unchanged re-list had swapped={swapped} reranked={reranked} \
             removed={removed} added={added}"
        ));
    }
    let (sent, applied) = {
        let seen = shared.0.lock().unwrap();
        (
            sent_after(&seen, trigger),
            seen.applied.iter().any(|a| a.ns > trigger),
        )
    };
    if let Some(sent) = sent {
        return Err(format!(
            "step 9: the unchanged re-list sent {} frames carrying added={} removed={}",
            sent.frames, sent.added, sent.removed
        ));
    }
    if applied {
        return Err("step 9: the mirror applied an update after the trigger".to_owned());
    }

    let mut line = Line::new("unchanged");
    line.ms("unchanged_start_ms", ms(trigger, start));
    line.ms("unchanged_end_ms", ms(trigger, end));
    line.put("unchanged_frames", 0);
    println!("{}", line.0);
    Ok(())
}

/// Steps 3 to 6: the first listing, to `complete` in both processes, then its settle. Returns
/// the search, the mirror's entries at `complete`, and the `first_listing` line.
fn first_listing(
    client: &SessionClient,
    server: &mut Server,
    shared: &Shared,
) -> Result<(Arc<FileSearch>, usize, Line), String> {
    let (server_before, _, _) = server.mem().map_err(|e| format!("step 3: {e}"))?;
    let client_before = live();

    let slot: Slot = Arc::default();
    let wake_shared = Arc::clone(shared);
    let wake_slot = Arc::clone(&slot);
    let wake: WakeFn = Arc::new(move || {
        let ns = now_ns();
        let Some(search) = search_in(&wake_slot) else {
            return;
        };
        let (entries, complete) = {
            let state = search.read();
            (state.entries.len(), state.complete)
        };
        wake_shared.0.lock().unwrap().applied.push(Applied {
            ns,
            entries,
            complete,
        });
        wake_shared.1.notify_all();
    });
    let started = now_ns();
    let file_search = Arc::new(client.start_file_search(wake));
    *slot.0.lock().unwrap() = Some(Arc::downgrade(&file_search));
    slot.1.notify_all();

    let found = wait_seen(shared, SEARCH_TIMEOUT, |seen| {
        let done = seen.applied.iter().position(|a| a.complete)?;
        let listed = seen.marks.iter().find_map(|m| match m {
            Mark::Listed(ns) => Some(*ns),
            _ => None,
        })?;
        Some((done, seen.applied[done], listed))
    });
    let Some((done, complete, listed)) = found else {
        return Err(format!(
            "step 4: no `complete` in the mirror, or no `listed` mark, within {SEARCH_TIMEOUT:?}"
        ));
    };

    let catchups = settle(shared, 0, complete.ns.max(listed)).ok_or(format!(
        "step 5: the first listing did not settle within {SETTLE_TIMEOUT:?}"
    ))?;

    let (server_settled, _, server_rss) = server.mem().map_err(|e| format!("step 6: {e}"))?;
    let client_settled = live();
    let watch_live = shared.0.lock().unwrap().marks.iter().find_map(|m| match m {
        Mark::WatchLive(ns) if *ns > started => Some(*ns),
        _ => None,
    });
    let entries = complete.entries;
    let mut line = Line::new("first_listing");
    match watch_live {
        Some(ns) => line.ms("watch_live_ms", ms(started, ns)),
        None => line.put("watch_live_ms", "none"),
    }
    line.ms("server_complete_ms", ms(started, listed));
    line.ms("client_complete_ms", ms(started, complete.ns));
    line.put("updates", done + 1);
    let catchups = catchups
        .iter()
        .map(|(ms, swapped)| format!("{ms:.1}:{swapped}"))
        .collect::<Vec<_>>();
    line.put(
        "catchup_relists",
        if catchups.is_empty() {
            "none".to_owned()
        } else {
            catchups.join(",")
        },
    );
    line.put("server_rss_mib", format!("{:.1}", mib(server_rss)));
    line.put("client_rss_mib", format!("{:.1}", mib(peak_rss_bytes())));
    line.bytes(
        "server_search_bytes",
        delta(server_before, server_settled),
        entries,
    );
    line.bytes(
        "client_search_bytes",
        delta(client_before, client_settled),
        entries,
    );
    Ok((file_search, entries, line))
}

/// The keys timed around the trigger.
struct Keys {
    /// The keys of step 11.
    before: Vec<Timed>,
    /// The keys sent after the trigger.
    after: Vec<Timed>,
}

/// The re-list's moments and memory, as the server and the client reported them.
struct Relist {
    /// The trigger.
    trigger: u64,
    /// The server's live bytes at step 10.
    server_reset: u64,
    /// The client's live bytes at step 10.
    client_reset: u64,
}

/// Steps 11 to 13: the keys before the trigger, the trigger, and the keys after it until the
/// client applied an update and [`TAIL`] more.
fn type_through(
    typist: &mut Typist<'_>,
    shared: &Shared,
    index: &Path,
    moved: &mut Option<IndexTime>,
) -> Result<(Keys, u64), String> {
    let mut before = Vec::with_capacity(PRE_KEYS);
    for _ in 0..PRE_KEYS {
        before.push(typist.key().map_err(|e| format!("step 11: {e}"))?);
    }
    let trigger = now_ns();
    IndexTime::step(moved, index).map_err(|e| format!("step 12: {e}"))?;
    let mut after = Vec::new();
    let mut until = None;
    loop {
        after.push(typist.key().map_err(|e| format!("step 13: {e}"))?);
        let now = now_ns();
        if until.is_none() {
            let seen = shared.0.lock().unwrap();
            until = seen
                .applied
                .iter()
                .find(|a| a.ns > trigger)
                .map(|a| a.ns + nanos(TAIL));
        }
        match until {
            Some(until) if now >= until => break,
            Some(_) => {}
            None if now >= trigger + nanos(RELIST_TIMEOUT) => {
                let seen = shared.0.lock().unwrap();
                let started = seen
                    .marks
                    .iter()
                    .any(|m| matches!(m, Mark::RelistStart(ns) if *ns > trigger));
                let swapped = seen.marks.iter().any(
                    |m| matches!(m, Mark::Relisted { ns, swapped: true, .. } if *ns > trigger),
                );
                let missing = if !started {
                    "the `relist-start` mark"
                } else if !swapped {
                    "a `relisted` mark with `swapped=true`"
                } else {
                    "the client's update"
                };
                return Err(format!(
                    "step 13: no {missing} within {RELIST_TIMEOUT:?} of the trigger"
                ));
            }
            None => {}
        }
    }
    Ok((Keys { before, after }, trigger))
}

/// Prints the `relist` line from the marks and updates after the trigger, and returns the
/// mirror's entries once it applied the re-list's change. Fails unless the re-list swapped, its
/// change added one entry and removed none, and the first update sent after it carried that.
fn relist_figures(
    shared: &Shared,
    relist: &Relist,
    server_peak: u64,
    server_rss: u64,
    client_peak: u64,
) -> Result<usize, String> {
    let trigger = relist.trigger;
    let found = wait_seen(shared, CHILD_TIMEOUT, |seen| {
        let start = seen.marks.iter().find_map(|m| match m {
            Mark::RelistStart(ns) if *ns > trigger => Some(*ns),
            _ => None,
        })?;
        let swap = seen.marks.iter().find_map(|m| match *m {
            Mark::Relisted {
                ns,
                swapped,
                removed,
                added,
                tree_us,
                live,
                peak,
                ..
            } if ns > start => Some((ns, swapped, removed, added, tree_us, live, peak)),
            _ => None,
        })?;
        let sent = sent_after(seen, swap.0)?;
        let applied = seen.applied.iter().find(|a| a.ns > trigger).copied()?;
        Some((start, swap, sent, applied))
    });
    let Some((
        start,
        (swap, swapped, removed, added, server_tree_us, live_at, peak_at),
        sent,
        applied,
    )) = found
    else {
        let seen = shared.0.lock().unwrap();
        return Err(format!(
            "step 14: the re-list's marks did not all arrive; the marks and updates from 20 s \
             before the trigger, in ms from it: {}",
            timeline(
                &seen,
                trigger.saturating_sub(nanos(Duration::from_secs(20))),
                trigger
            )
        ));
    };
    if !swapped {
        return Err("step 14: the re-list after the trigger did not swap".to_owned());
    }
    if added != 1 || removed != 0 {
        return Err(format!(
            "step 14: the re-list's change had added={added} removed={removed}, not one addition"
        ));
    }
    if sent.added != 1 || sent.removed != 0 {
        return Err(format!(
            "step 14: the update after the re-list carried added={} removed={}, not one addition",
            sent.added, sent.removed
        ));
    }
    let client = wait_seen(shared, CHILD_TIMEOUT, |seen| {
        seen.client_applies.iter().find(|c| c.ns > swap).copied()
    })
    .ok_or("step 14: no `file search update applied` event of the client after the swap")?;
    let n = applied.entries;
    let mut line = Line::new("relist");
    line.ms("relist_start_ms", ms(trigger, start));
    line.ms("relist_swap_ms", ms(trigger, swap));
    line.ms("relist_client_ms", ms(trigger, applied.ns));
    line.ms("relist_swap_client_ms", ms(swap, applied.ns));
    line.put("server_tree_us", server_tree_us);
    line.put("client_apply_us", client.apply_us);
    line.put("client_tree_us", client.tree_us);
    line.put("change_added", sent.added);
    line.put("change_removed", sent.removed);
    line.put("change_frames", sent.frames);
    line.put("change_frame_bytes", sent.bytes);
    line.put("client_entries", n);
    line.bytes("relist_extra_bytes", delta(relist.server_reset, peak_at), n);
    line.bytes("send_extra_bytes", delta(live_at, server_peak), n);
    line.bytes(
        "receive_extra_bytes",
        delta(relist.client_reset, client_peak),
        n,
    );
    line.put("server_rss_relist_mib", format!("{:.1}", mib(server_rss)));
    line.put(
        "client_rss_relist_mib",
        format!("{:.1}", mib(peak_rss_bytes())),
    );
    println!("{}", line.0);
    Ok(n)
}

/// Prints the `pause` line.
fn pause_figures(keys: &Keys) {
    let mut before: Vec<u64> = keys.before.iter().map(|k| k.latency()).collect();
    let median_before = median(&mut before);
    let over: Vec<&Timed> = keys
        .after
        .iter()
        .filter(|k| k.latency() > 2 * median_before)
        .collect();
    let max_after = keys.after.iter().map(|k| k.latency()).max().unwrap_or(0);
    let over_sum: u64 = over.iter().map(|k| k.latency()).sum();
    let span = match (over.first(), over.last()) {
        (Some(first), Some(last)) => ms(first.sent, last.shown),
        _ => 0.0,
    };
    let mut line = Line::new("pause");
    line.put("keys_before", keys.before.len());
    line.put(
        "median_before_us",
        format!("{:.0}", median_before as f64 / 1e3),
    );
    line.put("keys_after", keys.after.len());
    line.ms("max_after_ms", max_after as f64 / 1e6);
    line.put("over_2x_keys", over.len());
    line.ms("over_2x_ms", over_sum as f64 / 1e6);
    line.ms("over_2x_span_ms", span);
    println!("{}", line.0);
}

/// The frame of `value`, or the error that stopped it.
fn frame(value: &Value) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    wire::write_frame(&mut bytes, value).map_err(|e| format!("the frame did not write: {e}"))?;
    Ok(bytes)
}

/// The value of the pair named `key` in `map`, when `map` is a map that holds one.
fn member<'a>(map: &'a mut Value, key: &str) -> Option<&'a mut Value> {
    let Value::Map(pairs) = map else {
        return None;
    };
    pairs
        .iter_mut()
        .find(|(name, _)| name.as_str() == Some(key))
        .map(|(_, value)| value)
}

/// `value`, a `[name, body]` message, with the pair named `key` removed from each entry under the
/// body's `changes[*].added`.
fn without(value: &Value, key: &str) -> Value {
    let mut value = value.clone();
    let Value::Array(parts) = &mut value else {
        return value;
    };
    let Some(Value::Array(changes)) = parts.get_mut(1).and_then(|body| member(body, "changes"))
    else {
        return value;
    };
    for change in changes.iter_mut() {
        let Some(Value::Array(added)) = member(change, "added") else {
            continue;
        };
        for entry in added.iter_mut() {
            if let Value::Map(pairs) = entry {
                pairs.retain(|(k, _)| k.as_str() != Some(key));
            }
        }
    }
    value
}

/// Step 16: the structures rebuilt from `copy`, the mirror's entries, and `ranks`, the mirror's
/// ranks, and their `structures` line. `copy_bytes` and `clone_ms` are the copy's own.
fn structure_figures(
    copy: Vec<FileEntry>,
    ranks: MruRanks,
    copy_bytes: i64,
    clone_ms: f64,
) -> Result<(), String> {
    let n = copy.len();
    let mut line = Line::new("structures");
    line.bytes("entries_bytes", copy_bytes, n);
    line.ms("entries_clone_ms", clone_ms);

    let before = live();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for entry in &copy {
        seen.insert(entry.path.clone());
    }
    line.bytes("seen_bytes", delta(before, live()), n);
    drop(seen);

    let before = live();
    let t = now_ns();
    let tree = TreeIndex::build(&copy);
    let built = now_ns();
    line.bytes("tree_bytes", delta(before, live()), n);
    line.ms("tree_build_ms", ms(t, built));
    let t = now_ns();
    let cloned = tree.clone();
    line.ms("tree_clone_ms", ms(t, now_ns()));
    drop(cloned);
    drop(tree);

    let message = ServerMessage::FileSearch(FileSearchUpdate {
        search: 1,
        changes: vec![ListChange {
            removed: Vec::new(),
            added: copy,
        }],
        more: false,
        complete: true,
        truncated: false,
        ranks: Some(ranks),
    });
    let t = now_ns();
    let value = message
        .encode()
        .map_err(|e| format!("step 16: the list did not encode: {e}"))?;
    let bytes = frame(&value).map_err(|e| format!("step 16: {e}"))?;
    let encoded = now_ns();
    drop(message);
    line.bytes("list_frame_bytes", bytes.len() as i64, n);
    line.ms("encode_ms", ms(t, encoded));

    let t = now_ns();
    let decoded = wire::read_frame(&mut bytes.as_slice())
        .map_err(|e| format!("step 16: the frame did not read: {e}"))
        .and_then(|v| {
            ServerMessage::decode(v).map_err(|e| format!("step 16: the frame did not decode: {e}"))
        })?;
    line.ms("decode_ms", ms(t, now_ns()));
    let ServerMessage::FileSearch(mut unranked) = decoded else {
        return Err("step 16: the frame decoded as another message".to_owned());
    };
    unranked.ranks = None;
    let unranked = ServerMessage::FileSearch(unranked)
        .encode()
        .map_err(|e| format!("step 16: the list did not encode: {e}"))?;
    let smaller = frame(&unranked).map_err(|e| format!("step 16: {e}"))?;
    drop(unranked);
    line.bytes(
        "rank_frame_bytes",
        bytes.len() as i64 - smaller.len() as i64,
        n,
    );

    let smaller = frame(&without(&value, "display")).map_err(|e| format!("step 16: {e}"))?;
    line.bytes(
        "display_frame_bytes",
        bytes.len() as i64 - smaller.len() as i64,
        n,
    );
    println!("{}", line.0);
    Ok(())
}

/// The probe's arguments and what it derived from them.
struct Setup {
    /// The repository's canonical root.
    dir: PathBuf,
    /// Its index.
    index: PathBuf,
    /// The init file the server's core runs.
    init_lua: PathBuf,
}

/// Step 1: the arguments, the repository, the environment, and the temp state directory, made
/// the working directory.
fn setup(state: &Path) -> Result<Setup, String> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: file_list_session_probe <dir> [packages]";
    let dir = PathBuf::from(args.next().ok_or(usage)?);
    let packages = match args.next() {
        Some(p) => p
            .to_str()
            .and_then(|p| p.parse().ok())
            .ok_or(format!("{usage}: [packages] is not a number"))?,
        None => PACKAGES_DEFAULT,
    };
    if std::env::var("WOLF_NVIM_BIN").map_or(true, |v| v.trim().is_empty()) {
        return Err("WOLF_NVIM_BIN is not set. Enter the flake devShell first.".to_owned());
    }
    // Bazel's WOLF_NVIM_BIN is runfiles-relative: make it absolute, as grid_dump does.
    if let Some(bin) = env_path("WOLF_NVIM_BIN") {
        std::env::set_var("WOLF_NVIM_BIN", bin);
    }
    let init_lua = init_lua_path();
    let init_lua = std::fs::canonicalize(&init_lua).unwrap_or(init_lua);
    let cwd = std::env::current_dir().map_err(|e| format!("no working directory: {e}"))?;
    let dir = cwd.join(dir);
    if !dir.exists() {
        let made = now_ns();
        generate(&dir, packages);
        eprintln!(
            "generated {} listable files in {:.1}s",
            listable(packages),
            ms(made, now_ns()) / 1e3
        );
    }
    let dir = std::fs::canonicalize(&dir).map_err(|e| format!("no {}: {e}", dir.display()))?;
    let index = index_path(&dir)
        .filter(|i| i.is_file())
        .ok_or(format!("{usage}: {} has no git index", dir.display()))?;
    std::env::set_var("WOLF_STATE_DIR", state);
    std::env::set_current_dir(state).map_err(|e| format!("could not enter the state dir: {e}"))?;
    Ok(Setup {
        dir,
        index,
        init_lua,
    })
}

/// Steps 2 to 16, with `shared` the server's marks and the mirror's updates.
fn run(setup: &Setup, shared: &Shared) -> Result<(), String> {
    // Dropped after `server`, so the index's time goes back once the server has exited.
    let mut moved: Option<IndexTime> = None;
    let (mut server, socket) =
        Server::start(&setup.dir, &setup.init_lua, shared).map_err(|e| format!("step 2: {e}"))?;
    let stream = UnixStream::connect(&socket)
        .map_err(|e| format!("step 2: could not connect to {}: {e}", socket.display()))?;
    let (tx, rx) = mpsc::channel();
    let wake: WakeFn = Arc::new(move || {
        let _ = tx.send(());
    });
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .map_err(|e| format!("step 2: the client did not connect: {e}"))?;
    wait_flush(&client, &rx, CHILD_TIMEOUT, "the first flush", |c| {
        c.read_snapshot().seq >= 1
    })
    .map_err(|e| format!("step 2: {e}"))?;

    // Opened before the search, so the first listing's seed holds it: see the module doc.
    let (typing_dir, typing) = temp_file().map_err(|e| format!("step 2: {e}"))?;
    client.send_input(InputEvent::Open {
        path: typing.clone(),
    });
    wait_flush(&client, &rx, KEY_TIMEOUT, "the typing file to show", |c| {
        row0(c).contains(LINE)
    })
    .map_err(|e| format!("step 2: {e}"))?;
    wait_recent(&client, &typing).map_err(|e| format!("step 2: {e}"))?;

    let (file_search, entries, first) = first_listing(&client, &mut server, shared)?;
    let mut line = Line::new("run");
    line.put("entries", entries);
    line.put("root_bytes", setup.dir.as_os_str().len());
    line.put("entry_struct_bytes", std::mem::size_of::<FileEntry>());
    println!("{}", line.0);
    println!("{}", first.0);

    client.send_input(key(Key::Char('i')));
    let mut typist = Typist {
        client: &client,
        rx: &rx,
        sent: 0,
    };
    for _ in 0..WARM_UP {
        typist.key().map_err(|e| format!("step 7: {e}"))?;
    }

    let last = file_search
        .read()
        .entries
        .last()
        .map(|e| e.path.clone())
        .ok_or("step 8: the mirror holds no entry")?;
    rerank(setup, shared, &file_search, &last, &mut moved)?;
    unchanged(setup, shared, &mut moved)?;

    let forced = typing_dir.path().join("forced.md");
    std::fs::write(&forced, "x\n").map_err(|e| format!("step 10: no forced file: {e}"))?;
    let forced = std::fs::canonicalize(&forced).map_err(|e| format!("step 10: {e}"))?;
    MruStore::open(&std::env::current_dir().map_err(|e| format!("step 10: {e}"))?)
        .record(&setup.dir, &forced);

    let server_reset = server.reset_peak().map_err(|e| format!("step 10: {e}"))?;
    let client_reset = reset_peak() as u64;
    let (keys, trigger) = type_through(&mut typist, shared, &setup.index, &mut moved)?;

    let (_, server_peak, server_rss) = server.mem().map_err(|e| format!("step 14: {e}"))?;
    let client_peak = PEAK.load(Ordering::Relaxed) as u64;
    let relist = Relist {
        trigger,
        server_reset,
        client_reset,
    };
    let n = relist_figures(shared, &relist, server_peak, server_rss, client_peak)?;
    pause_figures(&keys);

    let before = live();
    let t = now_ns();
    let copy = file_search.read().entries.clone();
    let clone_ms = ms(t, now_ns());
    let copy_bytes = delta(before, live());
    let ranks = file_search.read().ranks.clone();
    if copy.len() != n {
        eprintln!(
            "probe: the mirror holds {} entries, {n} once it applied the re-list's change",
            copy.len()
        );
    }
    while rx.try_recv().is_ok() {}
    client.send_input(key(Key::Esc));
    // Its flush, so nvim has taken the key before the session ends.
    let _ = rx.recv_timeout(KEY_TIMEOUT);
    drop(file_search);
    client
        .shutdown()
        .map_err(|e| format!("step 15: the client did not shut down: {e}"))?;
    if !server.finish() {
        return Err(format!(
            "step 15: the server did not exit within {CHILD_TIMEOUT:?}"
        ));
    }
    drop(server);
    if let Some(mut moved) = moved.take() {
        moved.restore().map_err(|e| format!("step 15: {e}"))?;
    }
    eprintln!("probe: the server exited, and the index's time reads back as it was");
    structure_figures(copy, ranks, copy_bytes, clone_ms)
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == SERVE) {
        let Some(dir) = args.next() else {
            eprintln!("usage: file_list_session_probe {SERVE} <dir>");
            std::process::exit(2);
        };
        serve(PathBuf::from(dir));
    }
    let state = match tempfile::tempdir() {
        Ok(state) => state,
        Err(e) => {
            eprintln!("file_list_session_probe: no temp state dir: {e}");
            std::process::exit(1);
        }
    };
    let setup = match setup(state.path()) {
        Ok(setup) => setup,
        Err(e) => {
            eprintln!("file_list_session_probe: step 1: {e}");
            std::process::exit(2);
        }
    };
    let shared: Shared = Arc::default();
    if let Err(e) = tracing::subscriber::set_global_default(ClientMarks(Arc::clone(&shared))) {
        eprintln!("file_list_session_probe: the subscriber did not install: {e}");
        std::process::exit(1);
    }
    let result = run(&setup, &shared);
    let _ = std::env::set_current_dir(std::env::temp_dir());
    drop(state);
    if let Err(e) = result {
        eprintln!("file_list_session_probe: {e}");
        std::process::exit(1);
    }
}

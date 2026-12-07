//! Integration test of a content search dropped while its ripgrep is starting, with a query that
//! matches nothing: the dropped search still ends `rg`, so no `rg` child is left, live or unreaped,
//! and its worker, which has read no output, still finishes and fires its final wake.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`)
//! and the real pinned `rg` (via `WOLF_RG_BIN`, resolved by `common::rg_bin_or_skip`). A missing
//! `rg` fails the test rather than skipping it.
//!
//! ## Why this lives in its own binary
//!
//! The test compares the process's child processes with a baseline. libtest runs a binary's tests
//! on parallel threads of one process, so a neighbour's Neovim or `rg` would join the children.
//!
//! ## Premises about the components
//!
//! - `rg` blocks opening a FIFO named `.gitignore` in the search root, silent, until the FIFO is
//!   opened for writing or `rg` is killed. Measured on both workers with the pinned 15.2.0 and
//!   core's arguments: alive after 5 s with nothing on stdout or stderr, and ended by `SIGKILL`.
//!   So under a regression an `rg` that core never kills outlives the test, and so does its
//!   worker. The test checks this premise on every run with a search it leaves running for
//!   [`BLOCKED_HOLD`] before it drops it.
//! - The race. Each round drops its session as soon as `start_search` returns, while the worker
//!   is still starting `rg`. A regression fails as long as one of [`ROUNDS`] drops lands before
//!   the worker has made its `rg` reachable to the cancel.
//! - `common::child_labels` lists an exited child until it is reaped, so a leftover label is
//!   either an `rg` still running or one killed and never reaped: on Linux its state reads `Z`,
//!   and on macOS its name reads `<no name>`.
//!
//! On every failure path the test `SIGKILL`s each child outside the baseline before it panics,
//! since a blocked `rg` would otherwise keep its worker, and the core's shutdown, from ending.

mod common;

use std::collections::BTreeSet;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{start_core_at, POLL_INTERVAL};
use wolf_core::{SearchOptions, SearchSession, WakeFn, WolfCore};

/// How many searches the test starts and drops at once, each a try at the race.
const ROUNDS: usize = 4;

/// How long each dropped search may take to fire its final wake, and the process's children to
/// return to the baseline.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the premise check's search must stay running, blocked on the FIFO, before its drop.
const BLOCKED_HOLD: Duration = Duration::from_secs(1);

/// The query, which no file of the search root contains.
const NO_MATCH: &str = "zzqqxxnomatch";

/// The only regular file of the search root, which `rg` would search once past the FIFO.
const PLAIN_FILE: &str = "a.md";

/// The FIFO `rg` blocks on, under the ignore file's name, which `rg` reads on entering the root.
const FIFO_NAME: &str = ".gitignore";

/// A search for [`NO_MATCH`] in the Markdown files.
fn no_match() -> SearchOptions {
    SearchOptions {
        query: NO_MATCH.to_owned(),
        use_regex: false,
        case_sensitive: false,
        all_files: false,
    }
}

/// A `WakeFn` that sends on a channel of its own, with that channel's receiver.
fn counted_wake() -> (WakeFn, Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let wake: WakeFn = Arc::new(move || {
        let _ = tx.send(());
    });
    (wake, rx)
}

/// The pid of a `common::child_labels` label, its first token.
fn label_pid(label: &str) -> libc::pid_t {
    label
        .split_whitespace()
        .next()
        .and_then(|pid| pid.parse().ok())
        .unwrap_or_else(|| panic!("child label {label:?} does not start with a pid"))
}

/// The labels of this process's children whose pid is not in `baseline`.
fn children_outside(baseline: &BTreeSet<libc::pid_t>) -> Vec<String> {
    common::child_labels()
        .into_iter()
        .filter(|label| !baseline.contains(&label_pid(label)))
        .collect()
}

/// `SIGKILL`s each child outside `baseline`, so that a blocked `rg` lets its worker end, and
/// returns their labels as they were before the kill.
fn kill_children_outside(baseline: &BTreeSet<libc::pid_t>) -> Vec<String> {
    let extra = children_outside(baseline);
    for label in &extra {
        // SAFETY: kill takes a pid and a signal, and the pid is an unreaped child of this process.
        unsafe { libc::kill(label_pid(label), libc::SIGKILL) };
    }
    extra
}

/// Polls until no child of this process is outside `baseline`, and returns the last children
/// found outside it, empty when they returned within [`SETTLE_TIMEOUT`].
fn children_after_settle(baseline: &BTreeSet<libc::pid_t>) -> Vec<String> {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let extra = children_outside(baseline);
        if extra.is_empty() || Instant::now() >= deadline {
            return extra;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Makes the FIFO [`FIFO_NAME`] in `dir` and asserts that it is one.
fn make_fifo(dir: &Path) {
    let path = dir.join(FIFO_NAME);
    let c_path = CString::new(path.as_os_str().as_bytes()).expect("a temp path holds no NUL");
    // SAFETY: `c_path` is a NUL-terminated path.
    let rc = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
    assert_eq!(
        rc,
        0,
        "mkfifo {} failed: {}",
        path.display(),
        std::io::Error::last_os_error()
    );
    let kind = std::fs::symlink_metadata(&path)
        .unwrap_or_else(|e| panic!("failed to stat {}: {e}", path.display()))
        .file_type();
    assert!(
        kind.is_fifo(),
        "premise: {} must be a FIFO, which rg blocks opening; it is {kind:?}",
        path.display()
    );
}

/// Checks the premise on a search the test leaves running: its `rg` appears as a child, and
/// after [`BLOCKED_HOLD`] it is still there and the search has neither completed nor failed. Then
/// drops it, a cancel that lands after the worker has started `rg`, and waits for its final
/// wake. Its `rg` is left to the test's check of the children.
fn check_rg_blocks(core: &WolfCore, baseline: &BTreeSet<libc::pid_t>) {
    let (wake, wakes) = counted_wake();
    let session: SearchSession = core.start_search(no_match(), wake);

    let deadline = Instant::now() + SETTLE_TIMEOUT;
    while children_outside(baseline).is_empty() {
        assert!(
            Instant::now() < deadline,
            "premise: a running search must show its rg as a child within {SETTLE_TIMEOUT:?}; \
             none appeared outside the baseline {baseline:?}, so either rg never started or the \
             child reader does not see it, and no assertion on children here means anything"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
    std::thread::sleep(BLOCKED_HOLD);
    let running = children_outside(baseline);
    let (complete, error) = {
        let view = session.read();
        (view.complete, view.error.clone())
    };
    if complete || error.is_some() || running.is_empty() {
        let killed = kill_children_outside(baseline);
        panic!(
            "premise: rg must stay blocked on the FIFO {FIFO_NAME} for {BLOCKED_HOLD:?}, so that \
             an rg nothing kills outlives the test. After the hold the search reads complete \
             {complete} and error {error:?}, and the children outside the baseline are \
             {running:?}; killed now: {killed:?}"
        );
    }

    drop(session);
    if wakes.recv_timeout(SETTLE_TIMEOUT).is_err() {
        let killed = kill_children_outside(baseline);
        panic!(
            "a search dropped {BLOCKED_HOLD:?} after its rg started fired no final wake within \
             {SETTLE_TIMEOUT:?}, so its worker never finished. Children outside the baseline \
             {baseline:?}, killed now: {killed:?}"
        );
    }
}

/// [`ROUNDS`] searches for a query that matches nothing, each dropped as soon as it starts, each
/// fire their final wake and leave no `rg` child behind.
#[test]
fn a_search_dropped_while_rg_starts_leaves_no_rg() {
    common::rg_bin_or_skip()
        .expect("search_cancel drives the real pinned rg; WOLF_RG_BIN names no usable rg binary");
    common::require_nvim_bin();

    let dir = tempfile::tempdir().expect("failed to create the search root");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the search root");
    std::fs::write(
        cwd.join(PLAIN_FILE),
        "# Notes\n\nNothing here answers the query.\n",
    )
    .expect("failed to write the Markdown file");
    make_fifo(&cwd);

    let (core, _waiter) = start_core_at(cwd);
    let baseline: BTreeSet<libc::pid_t> = common::child_labels()
        .iter()
        .map(|label| label_pid(label))
        .collect();
    assert!(
        !baseline.is_empty(),
        "premise: the child reader must list the core's Neovim at the baseline; it lists none, so \
         an empty list after the drops would prove nothing"
    );

    check_rg_blocks(&core, &baseline);

    let wakes: Vec<Receiver<()>> = (0..ROUNDS)
        .map(|_| {
            let (wake, wakes) = counted_wake();
            drop(core.start_search(no_match(), wake));
            wakes
        })
        .collect();

    let deadline = Instant::now() + SETTLE_TIMEOUT;
    let silent: Vec<usize> = wakes
        .iter()
        .enumerate()
        .filter(|(_, wakes)| {
            wakes
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .is_err()
        })
        .map(|(round, _)| round)
        .collect();
    if !silent.is_empty() {
        let killed = kill_children_outside(&baseline);
        panic!(
            "rounds {silent:?} of {ROUNDS} fired no final wake within {SETTLE_TIMEOUT:?} of \
             their drop, so the worker of each never finished. Children outside the baseline \
             {baseline:?}, killed now: {killed:?}"
        );
    }

    let left = children_after_settle(&baseline);
    if !left.is_empty() {
        let killed = kill_children_outside(&baseline);
        panic!(
            "every dropped search fired its final wake, yet {SETTLE_TIMEOUT:?} later the \
             process still has children outside the baseline {baseline:?}: {left:?}; killed now: \
             {killed:?}"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

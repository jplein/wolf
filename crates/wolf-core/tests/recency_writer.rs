//! Real-nvim tests that a recency record waiting on a busy `wolf.sqlite` stalls neither the redraw
//! handler nor the input pump: with another connection holding the database's write lock, a `:cd`
//! holds back no redraw flush and an `Open` holds back no keystroke, and each record still lands
//! once the lock is released.
//!
//! Each case holds the write lock through a connection of its own on the binary's hermetic
//! `wolf.sqlite`, the file every core in the binary records into, so each holds
//! [`DATABASE_LOCK`] for its whole body.
//!
//! ## Premises about SQLite
//!
//! - A connection that ran `BEGIN IMMEDIATE` holds the write lock until it rolls back, and
//!   another connection that begins a write waits out its busy timeout for it. Each case checks
//!   the first half before relying on it: a connection with no busy timeout fails its own
//!   `BEGIN IMMEDIATE` while the lock is held.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use wolf_core::{InputEvent, Key, WolfCore};

/// How long a lowercase marker typed after the recorded action may take to show in the active
/// grid, while the record waits on the write lock.
///
/// A record made on the redraw handler or the input pump waits out `BUSY_TIMEOUT_MS` in
/// `crates/wolf-core/src/db.rs` before anything queued behind it runs, so the bound is half of
/// that timeout. Widen it toward that timeout if it flakes, never past it: at the timeout a
/// stalled handler and a free one read alike.
const STALL_BOUND: Duration = Duration::from_millis(1000);

/// Serializes the cases, which each lock the binary's one hermetic `wolf.sqlite`.
static DATABASE_LOCK: Mutex<()> = Mutex::new(());

/// Takes [`DATABASE_LOCK`], recovering from poisoning: a case that panicked released the
/// database's write lock when its connection dropped.
fn database_lock() -> MutexGuard<'static, ()> {
    DATABASE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The lowercase marker the `:cd` case types after it.
const CD_MARKER: &str = "cdmarkerquebec";

/// The lowercase marker the open case types into the opened file.
const OPEN_MARKER: &str = "openmarkersierra";

/// A connection holding `wolf.sqlite`'s write lock from [`WriteLock::take`] until
/// [`WriteLock::release`], or until it drops.
struct WriteLock {
    conn: rusqlite::Connection,
}

impl WriteLock {
    /// Takes the write lock of the binary's hermetic `wolf.sqlite`, and checks that another
    /// connection cannot begin a write while it is held.
    fn take() -> WriteLock {
        let db = common::hermetic_state_dir().join("wolf.sqlite");
        let conn = rusqlite::Connection::open(&db).expect("failed to open wolf.sqlite to lock it");
        conn.busy_timeout(Duration::from_secs(5))
            .expect("failed to set the blocker's busy timeout");
        conn.execute_batch("BEGIN IMMEDIATE")
            .expect("failed to take wolf.sqlite's write lock");

        let probe =
            rusqlite::Connection::open(&db).expect("failed to open wolf.sqlite to probe it");
        probe
            .busy_timeout(Duration::ZERO)
            .expect("failed to clear the probe's busy timeout");
        let begun = probe.execute_batch("BEGIN IMMEDIATE");
        assert!(
            begun.is_err(),
            "premise: another connection's BEGIN IMMEDIATE must fail while the blocker holds \
             wolf.sqlite's write lock; it succeeded, so no record waits on the lock and the case \
             proves nothing"
        );
        WriteLock { conn }
    }

    /// Rolls the blocker's transaction back, releasing the write lock.
    fn release(self) {
        self.conn
            .execute_batch("ROLLBACK")
            .expect("failed to release wolf.sqlite's write lock");
    }
}

/// A fresh tempdir and its canonical path, the core's launch cwd `T`.
fn launch_root() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create the launch tempdir");
    let root = fs::canonicalize(dir.path()).expect("failed to canonicalize the launch tempdir");
    (dir, root)
}

/// Starts a core in `root` and waits for its launch `wolf_cwd`, which records nothing, to land.
fn start_in(root: &Path) -> (WolfCore, common::FlushWaiter) {
    let (core, waiter) = common::start_core_at(root.to_path_buf());
    common::poll_until(
        &waiter,
        "live_cwd() to report the launch cwd",
        || core.live_cwd(),
        |cwd| cwd.as_deref() == Some(root),
    );
    (core, waiter)
}

/// Types `marker` in insert mode and returns once row 0 of the active grid shows it.
fn type_marker_and_wait(core: &WolfCore, waiter: &common::FlushWaiter, marker: &str) {
    core.send_input(common::ch('i'));
    common::type_str(core, marker);
    core.send_input(common::key(Key::Esc));
    common::poll_until(
        waiter,
        "row 0 of the active grid to show the typed marker",
        || core.read_snapshot().active_grid().row_text(0),
        |row| row.contains(marker),
    );
}

/// A `:cd` while another connection holds `wolf.sqlite`'s write lock holds back no redraw flush:
/// a marker typed after it shows within [`STALL_BOUND`], and the directory is recorded once the
/// lock is released.
#[test]
fn a_cd_while_the_database_is_locked_holds_back_no_flush() {
    let _serial = database_lock();
    let (_dir, root) = launch_root();
    let sub = root.join("sub");
    fs::create_dir(&sub).expect("failed to create sub/");
    let (core, waiter) = start_in(&root);

    let lock = WriteLock::take();
    let started = Instant::now();
    common::ex_command(&core, "cd sub");
    type_marker_and_wait(&core, &waiter, CD_MARKER);
    let elapsed = started.elapsed();
    lock.release();

    eprintln!("a_cd_while_the_database_is_locked_holds_back_no_flush: elapsed {elapsed:?}");
    assert!(
        elapsed < STALL_BOUND,
        "the marker typed after `:cd` took {elapsed:?} to show while another connection held \
         wolf.sqlite's write lock; the bound, half of db.rs's BUSY_TIMEOUT_MS, is {STALL_BOUND:?}"
    );

    common::poll_until(
        &waiter,
        "recent_dirs() to put sub/ on top once the lock is released; never means the `:cd`'s \
         record was lost",
        || core.recent_dirs(),
        |recent| recent.first() == Some(&sub),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// An `Open` while another connection holds `wolf.sqlite`'s write lock holds back no keystroke:
/// a marker typed into the opened file shows within [`STALL_BOUND`], and the open is recorded
/// once the lock is released.
#[test]
fn an_open_while_the_database_is_locked_holds_back_no_keystroke() {
    let _serial = database_lock();
    let (_dir, root) = launch_root();
    let opened = root.join("opened.txt");
    fs::write(&opened, "").expect("failed to write opened.txt");
    let (core, waiter) = start_in(&root);

    let lock = WriteLock::take();
    let started = Instant::now();
    core.send_input(InputEvent::Open {
        path: opened.clone(),
    });
    type_marker_and_wait(&core, &waiter, OPEN_MARKER);
    let elapsed = started.elapsed();
    lock.release();

    eprintln!("an_open_while_the_database_is_locked_holds_back_no_keystroke: elapsed {elapsed:?}");
    assert!(
        elapsed < STALL_BOUND,
        "the marker typed after the `Open` took {elapsed:?} to show while another connection \
         held wolf.sqlite's write lock; the bound, half of db.rs's BUSY_TIMEOUT_MS, is \
         {STALL_BOUND:?}"
    );

    common::poll_until(
        &waiter,
        "mru_recent() to hold opened.txt once the lock is released; never means the open's \
         record was lost",
        || {
            core.mru_recent()
                .into_iter()
                .map(|entry| fs::canonicalize(&entry.path).unwrap_or(entry.path))
                .collect::<Vec<_>>()
        },
        |recent| recent.contains(&opened),
    );

    core.shutdown().expect("shutdown should be Ok");
}

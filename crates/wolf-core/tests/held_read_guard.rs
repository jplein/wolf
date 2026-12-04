//! Integration tests of input and of the snapshot's writers against a snapshot read guard the
//! test holds, as a front-end holds one across a paint: a key reaches Neovim while the guard is
//! held and no toast shows, a toast that shows is dismissed by a key sent under the guard once
//! the guard drops, and a writer the guard blocks waits on the runtime's timer between tries
//! instead of spinning, then takes the lock once the guard drops.
//!
//! The key and toast cases drive a real, hermetic Neovim. The writer case runs none: it drives
//! [`SharedSnapshot::write_async`] on a current-thread runtime of its own and counts its polls.
//!
//! ## Premises
//!
//! - A freshly started core shows no toast. The key case asserts it before it takes the guard,
//!   since only input that finds no dismissable toast may pass a held guard.
//! - While the published snapshot is held, Neovim still reads input and answers RPCs, so a
//!   value written to a file by a typed `:call` shows what the keys before it did. The key case
//!   measures it: its probe under the guard reads the typed text back.
//! - After an `:echomsg`, `i` makes Neovim send no `msg_clear`, so only Wolf's dismissal hides
//!   the toast in the toast case. This file's green run does not measure it: a Neovim-side
//!   clear would pass that case with Wolf's dismissal gone. `messages.rs` rests on it too.
//! - tokio's timer counts whole milliseconds and rounds a deadline up, so a writer that sleeps
//!   on it between tries is polled about once a millisecond at most, while one that yields is
//!   polled again at once. [`MAX_POLLS`] over [`HOLD`] sits between the two.

mod common;

use std::future::Future;
use std::sync::mpsc;
use std::task::Poll;
use std::thread::sleep;
use std::time::Duration;

use common::{
    ch, ex_command, key, poll_until, probe_values, settle_for, type_str, FlushWaiter, FLUSH_TIMEOUT,
};
use wolf_core::{Key, SharedSnapshot, WolfCore};

/// Text typed in insert mode under the held guard. A fresh buffer holds nothing like it.
const TYPED_MARKER: &str = "guardedkeysnovember";

/// The `:echomsg` text the toast case shows.
const TOAST_MARKER: &str = "guarded toast oscar";

/// How long the toast case holds the guard after its key, so the key's batch is surely waiting
/// on the guard when it drops. Far above the pump's `INPUT_COALESCE_DELAY`.
const GUARD_HOLD: Duration = Duration::from_millis(300);

/// How long a dismissed toast is watched for coming back. Widen it if the case flakes.
const DISMISS_SETTLE: Duration = Duration::from_millis(1500);

/// The width of the writer case's snapshot.
const COLS: usize = 20;
/// The height of the writer case's snapshot.
const ROWS: usize = 6;

/// How long the writer case holds its reader once the writer has found the lock held.
const HOLD: Duration = Duration::from_millis(300);

/// How long after the reader drops the writer is given to report that it took the lock. A
/// writer that sleeps between tries retakes it within a timer tick or two.
const RETAKE_BOUND: Duration = Duration::from_secs(1);

/// The most polls the writer may make over [`HOLD`]. About one a millisecond is a writer that
/// sleeps between tries; one that yields makes tens of thousands or more in that time.
const MAX_POLLS: u64 = 1_000;

/// What a case reads of the toast. Owned, so no read guard outlives the read.
#[derive(Debug)]
struct ToastSeen {
    visible: bool,
    messages: usize,
    text: String,
}

impl ToastSeen {
    fn read(core: &WolfCore) -> Self {
        let snap = core.read_snapshot();
        let text = snap
            .toast
            .lines()
            .iter()
            .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            visible: snap.toast.visible,
            messages: snap.toast.messages.len(),
            text,
        }
    }

    fn dismissed(&self) -> bool {
        !self.visible && self.messages == 0
    }

    fn shows(&self, marker: &str) -> bool {
        self.visible && self.text.contains(marker)
    }
}

/// Starts a core at the default size.
fn start_core() -> (WolfCore, FlushWaiter) {
    common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS)
}

/// With no toast showing, keys sent while the test holds a snapshot read guard reach Neovim
/// before the guard drops, and the redraw they bring is published once it does.
///
/// The probe under the guard is bounded by [`FLUSH_TIMEOUT`]. Its timeout there means the keys,
/// or the probe's own `:call` behind them, waited on the guard.
#[test]
fn a_key_reaches_neovim_under_a_held_read_guard_while_no_toast_shows() {
    let (core, waiter) = start_core();
    let dir = tempfile::tempdir().expect("failed to create probe tempdir");
    let probe = dir.path().join("probe.txt");

    let before = ToastSeen::read(&core);
    assert!(
        before.dismissed(),
        "premise: a freshly started core must show no toast, or this case tests input against a \
         showing toast; it reads {before:?}"
    );

    let guard = core.read_snapshot();
    core.send_input(ch('i'));
    type_str(&core, TYPED_MARKER);
    core.send_input(key(Key::Esc));
    let line = probe_values(&core, &["getline(1)"], &probe).remove(0);
    assert_eq!(
        line, TYPED_MARKER,
        "keys sent under a held read guard with no toast showing must reach Neovim before the \
         guard drops; line 1 of Neovim's buffer reads {line:?}, not the typed {TYPED_MARKER:?}"
    );
    drop(guard);

    poll_until(
        &waiter,
        &format!(
            "positive control: the active grid's row 0 to show {TYPED_MARKER:?} once the guard \
             dropped; a timeout means the redraw of the typed keys was never published"
        ),
        || core.read_snapshot().active_grid().row_text(0),
        |row| row.contains(TYPED_MARKER),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A key sent while a toast shows and the test holds a snapshot read guard dismisses the toast
/// once the guard drops, and the toast stays dismissed.
#[test]
fn a_toast_showing_under_a_held_read_guard_is_dismissed_once_it_drops() {
    let (core, waiter) = start_core();
    ex_command(&core, &format!("echomsg \"{TOAST_MARKER}\""));
    poll_until(
        &waiter,
        &format!("premise: the :echomsg to show {TOAST_MARKER:?} in Snapshot.toast"),
        || ToastSeen::read(&core),
        |seen| seen.shows(TOAST_MARKER),
    );

    let guard = core.read_snapshot();
    core.send_input(ch('i'));
    sleep(GUARD_HOLD);
    drop(guard);

    poll_until(
        &waiter,
        "the toast to be dismissed (hidden, no messages) once the guard dropped; a timeout \
         means the key sent under the guard never dismissed it",
        || ToastSeen::read(&core),
        ToastSeen::dismissed,
    );
    settle_for(&waiter, DISMISS_SETTLE);
    let seen = ToastSeen::read(&core);
    assert!(
        seen.dismissed(),
        "the toast was dismissed after the guard dropped and then came back within \
         {DISMISS_SETTLE:?}: {seen:?}. A later publish showed it again, so the dismissal does \
         not hold."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A writer that finds the snapshot held by a reader waits without being polled again and
/// again, and takes the lock soon after the reader drops.
#[test]
fn a_writer_blocked_by_a_held_reader_sleeps_and_takes_the_lock_once_it_drops() {
    let shared = SharedSnapshot::new(COLS, ROWS);
    let reader = shared.read();
    let (blocked_tx, blocked_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let writer = shared.clone();
    let thread = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("current-thread runtime with a timer");
        let mut write = std::pin::pin!(writer.write_async());
        let mut polls: u64 = 0;
        rt.block_on(std::future::poll_fn(|cx| {
            polls += 1;
            match write.as_mut().poll(cx) {
                Poll::Ready(guard) => {
                    drop(guard);
                    Poll::Ready(())
                }
                Poll::Pending => {
                    if polls == 1 {
                        let _ = blocked_tx.send(());
                    }
                    Poll::Pending
                }
            }
        }));
        let _ = done_tx.send(polls);
    });

    blocked_rx.recv_timeout(FLUSH_TIMEOUT).unwrap_or_else(|e| {
        panic!(
            "premise: the writer's first try must find the lock held by the test's reader \
             within {FLUSH_TIMEOUT:?}, but it reported nothing ({e}): it took the lock past a \
             held reader, or never ran"
        )
    });
    sleep(HOLD);
    drop(reader);

    let polls = done_rx.recv_timeout(RETAKE_BOUND).unwrap_or_else(|e| {
        panic!(
            "a writer blocked by a reader for {HOLD:?} must take the lock within \
             {RETAKE_BOUND:?} of the reader dropping, but it reported nothing ({e})"
        )
    });
    thread.join().expect("the writer thread must not panic");
    assert!(
        polls < MAX_POLLS,
        "a writer blocked by a reader for {HOLD:?} was polled {polls} times, against at most \
         {MAX_POLLS} for one that waits a timer tick between tries: it was polled again \
         without waiting, so its worker ran it for the whole hold"
    );
}

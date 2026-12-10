//! Close Tab's, Close Window's and Quit's checks while the tab's Neovim waits on the user.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`),
//! with no `WOLF_RPC_TIMEOUT_MS`, so a call Neovim holds back costs `RPC_TIMEOUT_DEFAULT`, five
//! seconds. Each case sets up one wait and asserts that `request_close_tab`, `request_unsaved`
//! and `show_unsaved` each answer within [`RETURN_BOUND`], with `Waiting`, `Waiting` and `false`,
//! and `window_cursor` with the cursor read before the wait; that `liveness()` stays `Alive`;
//! that once the wait is answered nothing closes or is queued to close; and that Neovim answers
//! the checks again.
//!
//! ## Measured premises (pinned Neovim 0.12.6)
//!
//! Recorded in `notes/wolf-core/threading.md#threading-and-locking`.
//!
//! - After `<C-w>` and after a count, `nvim_get_mode` answers at once with `blocking: true`,
//!   while any other request on the channel waits for the next key. With a `<C-w>` mapping
//!   defined, `blocking` stays `true` past `timeoutlen`.
//! - At `:write`'s overwrite question, `nvim_get_mode` answers `r?` with `blocking: false`, and
//!   an ordinary request is answered but runs inside the prompt. So the prompt case pins the
//!   prompt-mode half of the wait rule, which `blocking` alone misses.
//! - `:write` runs `BufWritePre` before its overwrite question (`src/nvim/bufwrite.c` at
//!   `v0.12.6`). While that autocmd runs `:sleep`, `nvim_get_mode` answers at once with mode `n`
//!   and `blocking: false`, which reads as not waiting, so a check sent then waits until the
//!   question shows.
//!
//! Without the probe, every check here but `window_cursor`, which reads the snapshot, would wait
//! out the five-second budget, mark the tab `NotResponding`, and leave the call queued, to run
//! once the wait is answered.
//!
//! Each case's body takes any `CoreApi` and runs twice: `<name>` on a `WolfCore` in process, and
//! `<name>_through_server` on a `SessionClient` through a session server, where each check is a
//! request the server runs on its core.

mod common;

use std::time::{Duration, Instant};

use common::{ch, ctrl, key, poll_until, settle_for, DiskConflict, FlushWaiter};
use tempfile::NamedTempFile;
use wolf_core::{
    CloseTabAnswer, Command, CoreApi, InputEvent, Key, Liveness, UnsavedAnswer, WindowCursor,
};

/// The bound each check must answer within while Neovim waits: a fifth of the default RPC
/// budget, so an answer under it cannot be a call that was sent and timed out.
const RETURN_BOUND: Duration = Duration::from_secs(1);

/// How long a case drains after answering the wait before it asserts nothing was queued to
/// close, long enough for a call held back by the wait to have run and notified `close_tab`.
const ANSWER_SETTLE: Duration = Duration::from_millis(500);

/// How long [`close_checks_wait_when_the_prompt_follows_a_pumping_call`]'s `BufWritePre` sleeps
/// before the overwrite question. It must outlast [`SAVE_GAP`], so the check is asked mid-sleep,
/// and stay well under [`RETURN_BOUND`].
const WRITE_PRE_SLEEP_MS: u64 = 500;

/// How long [`close_checks_wait_when_the_prompt_follows_a_pumping_call`] waits after `Save`
/// before it checks, long enough for the pump to have sent the `Save`.
const SAVE_GAP: Duration = Duration::from_millis(150);

/// An unmodified file, so a Close Tab check Neovim runs would answer `Closing` and notify
/// `close_tab`.
const DOC: &str = "# Close Waiting\n\nbody line\n";

/// Runs `call` and returns its result with how long it took.
fn timed<T>(call: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let result = call();
    (result, start.elapsed())
}

/// Asserts that `took`, the time a check named `what` took while Neovim waits after `wait`, is
/// under [`RETURN_BOUND`].
fn assert_prompt(what: &str, wait: &str, took: Duration) {
    assert!(
        took < RETURN_BOUND,
        "{what} took {took:?} while Neovim waits after {wait}, not under {RETURN_BOUND:?}. About \
         five seconds means the call was sent and waited out the RPC budget as a stall, which \
         freezes the UI thread on every Close and Quit while a key is pending"
    );
}

/// Steps 1 and 2 of every case: each check answers its waiting value at once, and the tab is
/// not marked as stalled. `win` is the tab's active window and `view` its cursor, both read
/// before the wait.
fn assert_checks_wait<C: CoreApi>(core: &C, win: i64, view: WindowCursor, wait: &str) {
    let (close, took) = timed(|| core.request_close_tab());
    assert_eq!(
        close,
        CloseTabAnswer::Waiting,
        "request_close_tab() while Neovim waits after {wait} must answer Waiting, so the tab is \
         kept and raised. NoAnswer means the check was sent and timed out, so the tab would \
         close unchecked; Refused or Closing means Neovim ran it, inside the wait"
    );
    assert_prompt("request_close_tab()", wait, took);

    let (unsaved, took) = timed(|| core.request_unsaved());
    assert_eq!(
        unsaved,
        UnsavedAnswer::Waiting,
        "request_unsaved() while Neovim waits after {wait} must answer Waiting, so Close Window \
         and Quit refuse. NoAnswer means the ask was sent and timed out, so the tab would count \
         as clean; Clean or Unsaved means Neovim ran it, inside the wait"
    );
    assert_prompt("request_unsaved()", wait, took);

    let (cursor, took) = timed(|| core.window_cursor(win));
    assert_eq!(
        cursor,
        Some(view),
        "window_cursor({win}) while Neovim waits after {wait} must answer {view:?}, the cursor \
         read before the wait, so a capture during the wait saves it. None means it answered \
         nothing for a live window; another cursor means it read another view than the one \
         Neovim flushed"
    );
    assert_prompt("window_cursor()", wait, took);

    let (shown, took) = timed(|| core.show_unsaved());
    assert!(
        !shown,
        "show_unsaved() while Neovim waits after {wait} must answer false, sending nothing; true \
         means Neovim echoed E37 or E162 inside the wait"
    );
    assert_prompt("show_unsaved()", wait, took);

    assert_eq!(
        core.liveness(),
        Liveness::Alive,
        "liveness() must stay Alive while Neovim waits after {wait}: a Neovim that answers the \
         probe is not stalled. NotResponding puts the stall overlay over a working editor; Dead \
         means Neovim died"
    );
}

/// Step 3 of every case, once the wait is answered: nothing was closed or queued to close.
fn assert_nothing_closes<C: CoreApi>(core: &C, waiter: &FlushWaiter, wait: &str) {
    settle_for(waiter, ANSWER_SETTLE);
    let drained = core.drain_commands();
    assert!(
        !drained.contains(&Command::CloseTab),
        "answering the wait after {wait} must notify no close_tab; got {drained:?}. A CloseTab \
         means a check was sent despite the wait and ran once Neovim was free, so the tab \
         closes after the front-end kept it"
    );
}

/// Polls `request_unsaved()` until it answers something other than `Waiting`, and returns that.
fn unsaved_once_answered<C: CoreApi>(core: &C, waiter: &FlushWaiter, wait: &str) -> UnsavedAnswer {
    poll_until(
        waiter,
        &format!(
            "request_unsaved() to stop answering Waiting once the wait after {wait} is answered"
        ),
        || core.request_unsaved(),
        |answer| *answer != UnsavedAnswer::Waiting,
    )
}

/// Polls `window_cursor(win)` until it reads a cursor, once Neovim has flushed one, and returns it.
fn flushed_view<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64) -> WindowCursor {
    poll_until(
        waiter,
        &format!("premise: window_cursor({win}) to read the cursor before any wait"),
        || core.window_cursor(win),
        Option::is_some,
    )
    .expect("poll_until returned only once window_cursor answered")
}

/// On `started`, an unmodified tab, sends `pending`, a key Neovim then waits after, and runs
/// every check; then answers with Escape and asserts that Neovim answers again.
fn check_a_pending_key<C: CoreApi>(
    (core, waiter, _file): (C, FlushWaiter, NamedTempFile),
    pending: InputEvent,
    wait: &str,
) {
    let win = common::active_window(&core, &waiter);
    let view = flushed_view(&core, &waiter, win);
    let _ = core.drain_commands();

    core.send_input(pending);
    poll_until(
        &waiter,
        &format!(
            "request_unsaved() to answer Waiting after {wait}. Clean throughout means the probe \
             does not read `blocking` as a wait; NoAnswer means the ask was sent and timed out"
        ),
        || core.request_unsaved(),
        |answer| *answer == UnsavedAnswer::Waiting,
    );

    assert_checks_wait(&core, win, view, wait);

    core.send_input(key(Key::Esc));
    assert_nothing_closes(&core, &waiter, wait);

    let after = unsaved_once_answered(&core, &waiter, wait);
    assert_eq!(
        after,
        UnsavedAnswer::Clean,
        "once Escape answers the wait after {wait}, request_unsaved() on the unmodified tab must \
         answer Clean; NoAnswer means Neovim still holds requests back"
    );
    assert!(
        core.window_cursor(win).is_some(),
        "once Escape answers the wait after {wait}, window_cursor({win}) must still read the \
         cursor; None means it answers nothing for a window that is still open"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// T1. While Neovim waits for the window command after `<C-w>`, every check answers at once.
#[test]
fn close_checks_wait_after_ctrl_w() {
    let started = common::start_core_with_temp_md(DOC);
    check_a_pending_key(started, ctrl(Key::Char('w')), "<C-w>");
}

/// T1 through a session server.
#[test]
fn close_checks_wait_after_ctrl_w_through_server() {
    let started = common::start_served_with_temp_md(DOC);
    check_a_pending_key(started, ctrl(Key::Char('w')), "<C-w>");
}

/// T2. While Neovim waits for the command after a count, every check answers at once.
#[test]
fn close_checks_wait_after_a_count() {
    check_a_pending_key(common::start_core_with_temp_md(DOC), ch('3'), "the count 3");
}

/// T2 through a session server.
#[test]
fn close_checks_wait_after_a_count_through_server() {
    check_a_pending_key(
        common::start_served_with_temp_md(DOC),
        ch('3'),
        "the count 3",
    );
}

/// `:write`'s y/n question is up on the command line.
fn save_prompt_showing<C: CoreApi>(core: &C) -> bool {
    let snap = core.read_snapshot();
    snap.cmdline.active && snap.cmdline.prompt.contains("(y/n)")
}

/// T3. While `:write`'s overwrite question waits for its answer, every check answers at once,
/// and the declined save leaves the tab unsaved.
#[test]
fn close_checks_wait_at_the_overwrite_prompt() {
    overwrite_prompt_case(common::start_core_with_disk_conflict());
}

/// T3 through a session server.
#[test]
fn close_checks_wait_at_the_overwrite_prompt_through_server() {
    overwrite_prompt_case(common::start_served_with_disk_conflict());
}

/// T3's body, on `c`.
fn overwrite_prompt_case<C: CoreApi>(c: DiskConflict<C>) {
    const WAIT: &str = "`:write`'s overwrite prompt";
    let win = common::active_window(&c.core, &c.waiter);
    let view = flushed_view(&c.core, &c.waiter, win);
    let _ = c.core.drain_commands();

    c.core.send_input(InputEvent::Save);
    poll_until(
        &c.waiter,
        "`:write`'s (y/n) prompt for a file changed on disk",
        || save_prompt_showing(&c.core),
        |&up| up,
    );

    assert_checks_wait(&c.core, win, view, WAIT);
    assert!(
        save_prompt_showing(&c.core),
        "the prompt must still be up after the checks, or they did not run while Neovim waited"
    );

    c.core.send_input(ch('n'));
    poll_until(
        &c.waiter,
        "the prompt to close after `n`",
        || save_prompt_showing(&c.core),
        |&up| !up,
    );
    assert_nothing_closes(&c.core, &c.waiter, WAIT);

    let after = unsaved_once_answered(&c.core, &c.waiter, WAIT);
    assert_eq!(
        after,
        UnsavedAnswer::Unsaved,
        "once `n` declines the save, request_unsaved() must answer Unsaved, since the edit is \
         still unwritten; Clean means the save went through, NoAnswer that Neovim still holds \
         requests back"
    );

    let DiskConflict { core, .. } = c;
    core.shutdown().expect("shutdown should be Ok");
}

/// T4. A check asked while `:write`'s `BufWritePre` sleeps, before the overwrite question shows,
/// answers `Waiting` once the question shows, and the declined save leaves the tab unsaved.
#[test]
fn close_checks_wait_when_the_prompt_follows_a_pumping_call() {
    pumping_call_case(common::start_core_with_disk_conflict());
}

/// T4 through a session server.
#[test]
fn close_checks_wait_when_the_prompt_follows_a_pumping_call_through_server() {
    pumping_call_case(common::start_served_with_disk_conflict());
}

/// T4's body, on `c`.
fn pumping_call_case<C: CoreApi>(c: DiskConflict<C>) {
    const WAIT: &str = "`:write`'s overwrite prompt behind a sleeping `BufWritePre`";
    let win = common::active_window(&c.core, &c.waiter);
    let view = flushed_view(&c.core, &c.waiter, win);
    let _ = c.core.drain_commands();

    common::ex_command(
        &c.core,
        &format!("autocmd BufWritePre * sleep {WRITE_PRE_SLEEP_MS}m"),
    );
    c.core.send_input(InputEvent::Save);
    std::thread::sleep(SAVE_GAP);

    let (close, took) = timed(|| c.core.request_close_tab());
    assert_eq!(
        close,
        CloseTabAnswer::Waiting,
        "request_close_tab(), asked while `BufWritePre` sleeps before the overwrite question, \
         must answer Waiting once the question shows. NoAnswer means the pump stopped asking \
         Neovim after the sleep's `blocking: false` answer, so the check waited out the RPC \
         budget; Refused or Closing means Neovim ran it, inside the sleep or the prompt"
    );
    assert_prompt("request_close_tab()", WAIT, took);

    poll_until(
        &c.waiter,
        "`:write`'s (y/n) prompt for a file changed on disk, after `BufWritePre`'s sleep",
        || save_prompt_showing(&c.core),
        |&up| up,
    );
    assert_checks_wait(&c.core, win, view, WAIT);

    c.core.send_input(ch('n'));
    poll_until(
        &c.waiter,
        "the prompt to close after `n`",
        || save_prompt_showing(&c.core),
        |&up| !up,
    );
    assert_nothing_closes(&c.core, &c.waiter, WAIT);

    let after = unsaved_once_answered(&c.core, &c.waiter, WAIT);
    assert_eq!(
        after,
        UnsavedAnswer::Unsaved,
        "once `n` declines the save, request_unsaved() must answer Unsaved, since the edit is \
         still unwritten; Clean means the save went through, NoAnswer that Neovim still holds \
         requests back"
    );

    let DiskConflict { core, .. } = c;
    core.shutdown().expect("shutdown should be Ok");
}

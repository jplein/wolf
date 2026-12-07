//! Integration test: a bridged call that panics answers its neutral value, and only its own core
//! dies.
//!
//! Two real cores, A and B, share one process. A call on A panics inside `wolf_ffi::guarded`, and
//! the test then checks, in this order: the call returned the neutral value and the process is
//! still running; A reads `DEAD` and will not restart itself, as a Neovim that died does, so a
//! front-end shows its crash overlay; A's Neovim was killed, not shut down, so its unsaved
//! buffers keep their swap files; B still takes input and fires its wake; and A's wake fired on
//! the calling thread, during the call, so a front-end learns of the dead core at once.
//!
//! A process that aborted at the panic runs no later assertion: the test binary dies of
//! `SIGABRT` and the run reports a crash rather than a failed assertion.
//!
//! Each core types a `VimLeavePre` autocmd that writes a `left` file into a directory of its own.
//! The premise, about Neovim: the autocmd runs on the `qa!` a core's shutdown sends, and not on
//! the kill of its process. B's shutdown at the end measures the first half on every run, so A's
//! missing `left` file reads as a kill and never as an autocmd that does not run.
//!
//! One `#[test]`, since it registers the process-wide wake.

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::thread::sleep;
use std::time::Instant;

use common::{char_key, send_ex_command, start_attached, CYCLE_SETTLE};
use wolf_ffi::{guarded, wolf_ffi_set_wake, FfiFrame, WolfCoreHandle};
use wolf_test_support::{FLUSH_TIMEOUT, POLL_INTERVAL};

/// What [`panicking_call`] returns when its body panics: a value no real answer of it holds.
const NEUTRAL: u64 = 0xDEAD;

/// `liveness()` of a running Neovim (`mod liveness`'s `ALIVE`).
const ALIVE: u8 = 0;

/// `liveness()` of a dead Neovim or a gone core (`mod liveness`'s `DEAD`).
const DEAD: u8 = 2;

/// Text typed into B after A's panic: nothing typed before it holds it.
const MARKER_B: &str = "QXBSURVIVESQX";

/// The wakes fired so far, by the firing core's token.
static WAKE_COUNTS: Mutex<BTreeMap<u64, u32>> = Mutex::new(BTreeMap::new());

thread_local! {
    /// The tokens of the wakes fired on this thread, in order.
    static WOKEN_HERE: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// The registered wake: counts one wake for `token`, and records it on the firing thread.
extern "C" fn recording_wake(token: u64) {
    *WAKE_COUNTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(token)
        .or_insert(0) += 1;
    let _ = WOKEN_HERE.try_with(|woken| woken.borrow_mut().push(token));
}

/// The wakes fired so far for `token`.
fn wake_count(token: u64) -> u32 {
    WAKE_COUNTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&token)
        .copied()
        .unwrap_or(0)
}

/// A bridged entry point whose body panics, with the frame shape of a swift-bridge shim calling a
/// guarded `WolfCoreHandle` method: an `extern "C"` function whose body is one call of
/// [`guarded`].
///
/// No build of the library holds a deliberate panic, so the test declares its own; see
/// notes/crates-wolf-ffi-src-decisions.md#every-bridged-call-is-guarded
extern "C" fn panicking_call(handle: &WolfCoreHandle) -> u64 {
    guarded(Some(handle), NEUTRAL, || {
        panic!("panic_guard: a deliberate panic")
    })
}

/// Every cell's text of `frame`, row-major.
fn frame_text(frame: &FfiFrame) -> String {
    frame.cells().into_iter().map(|cell| cell.text).collect()
}

/// Whether `path` exists within [`FLUSH_TIMEOUT`].
fn wait_for_file(path: &Path) -> bool {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while Instant::now() < deadline {
        if path.exists() {
            return true;
        }
        sleep(POLL_INTERVAL);
    }
    path.exists()
}

/// Types into `handle` a `VimLeavePre` autocmd that writes `<dir>/left`, and waits until its
/// Neovim has run the line, which writes `<dir>/armed` after the autocmd.
fn arm_leave_sentinel(handle: &WolfCoreHandle, core: &str, dir: &Path) {
    let shown = dir.display();
    send_ex_command(
        handle,
        &format!(
            ":lua vim.api.nvim_create_autocmd('VimLeavePre', {{ callback = function() \
             vim.fn.writefile({{ 'left' }}, '{shown}/left') end }}); \
             vim.fn.writefile({{ 'armed' }}, '{shown}/armed')"
        ),
    );
    let armed = dir.join("armed");
    assert!(
        wait_for_file(&armed),
        "core {core} never wrote {} within {FLUSH_TIMEOUT:?}, so its VimLeavePre autocmd was \
         never created and the `left` checks below would prove nothing",
        armed.display()
    );
}

#[test]
fn a_panicking_call_answers_neutral_and_kills_only_its_core() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    wolf_ffi_set_wake(Some(recording_wake));

    // --- 1. Two cores ---------------------------------------------------------------------------
    let cwd_a = tempfile::tempdir().expect("failed to create the temp cwd of A");
    let cwd_b = tempfile::tempdir().expect("failed to create the temp cwd of B");
    let a = start_attached(&cwd_a);
    let b = start_attached(&cwd_b);
    let token_a = a.wake_token();
    let token_b = b.wake_token();
    assert_eq!(
        a.liveness(),
        ALIVE,
        "core A reads liveness {} before any panic, not {ALIVE} (alive), so a `DEAD` after the \
         panic would prove nothing",
        a.liveness()
    );

    // --- 2. A `left` file each core's Neovim writes as it quits ---------------------------------
    let leave_a = tempfile::tempdir().expect("failed to create A's sentinel dir");
    let leave_b = tempfile::tempdir().expect("failed to create B's sentinel dir");
    arm_leave_sentinel(&a, "A", leave_a.path());
    arm_leave_sentinel(&b, "B", leave_b.path());

    // --- 3. The panicking call ------------------------------------------------------------------
    WOKEN_HERE.with(|woken| woken.borrow_mut().clear());
    let answer = panicking_call(&a);
    let woken_during_call = WOKEN_HERE.with(|woken| woken.borrow().clone());
    assert_eq!(
        answer, NEUTRAL,
        "the panicking call returned {answer:#x}, not its neutral value {NEUTRAL:#x}"
    );

    // --- 4. A reads dead ------------------------------------------------------------------------
    assert_eq!(
        a.liveness(),
        DEAD,
        "after the panic core A reads liveness {}, not {DEAD} (dead): {ALIVE} means its core was \
         left running, so a front-end would show no crash overlay",
        a.liveness()
    );

    // --- 5. A does not restart itself -----------------------------------------------------------
    assert!(
        !a.may_auto_restart(),
        "after the panic core A answers may_auto_restart() true, so a front-end would wait for a \
         restart that cannot come instead of showing the crash overlay"
    );

    // --- 6. A was killed, not shut down ---------------------------------------------------------
    sleep(CYCLE_SETTLE);
    let left_a = leave_a.path().join("left");
    assert!(
        !left_a.exists(),
        "{} exists after the panic: A's Neovim ran its VimLeavePre autocmd, so it quit as a \
         shutdown's `qa!` makes it, which deletes the swap files of its unsaved buffers, rather \
         than being killed",
        left_a.display()
    );

    // --- 7. B keeps working ---------------------------------------------------------------------
    let before = frame_text(&b.read_frame());
    assert!(
        !before.contains(MARKER_B),
        "B's frame holds {MARKER_B:?} before it is typed, so its appearance would prove nothing"
    );
    let baseline_b = wake_count(token_b);
    b.send_key(char_key('i'));
    for c in MARKER_B.chars() {
        b.send_key(char_key(c));
    }
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut text_b = frame_text(&b.read_frame());
    while Instant::now() < deadline
        && !(text_b.contains(MARKER_B) && wake_count(token_b) > baseline_b)
    {
        sleep(POLL_INTERVAL);
        text_b = frame_text(&b.read_frame());
    }
    assert!(
        text_b.contains(MARKER_B),
        "B's frame never showed the typed {MARKER_B:?} within {FLUSH_TIMEOUT:?} after A's panic \
         (got {text_b:?})"
    );
    assert!(
        wake_count(token_b) > baseline_b,
        "typing into B after A's panic fired no wake of B's token {token_b} within \
         {FLUSH_TIMEOUT:?}: baseline {baseline_b}, now {}",
        wake_count(token_b)
    );

    // --- 8. A's wake fired on the calling thread, during the call --------------------------------
    assert!(
        woken_during_call.contains(&token_a) && !woken_during_call.contains(&token_b),
        "the wakes fired on the calling thread during the panicking call were \
         {woken_during_call:?}; they should hold A's token {token_a} and not B's {token_b}. \
         Without A's, a front-end learns of the dead core only at an unrelated wake"
    );

    // --- 9. Teardown, and the premise of step 6 ------------------------------------------------
    b.shutdown();
    let left_b = leave_b.path().join("left");
    assert!(
        wait_for_file(&left_b),
        "{} does not exist within {FLUSH_TIMEOUT:?} of B's shutdown: B's Neovim did not run its \
         VimLeavePre autocmd on the shutdown's `qa!`, so the absence of A's `left` file in step 6 \
         proves nothing",
        left_b.display()
    );
    wolf_ffi_set_wake(None);
}

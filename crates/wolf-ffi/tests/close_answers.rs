//! The close answers that cross the bridge for a Neovim that waits on the user, and
//! `WolfCoreHandle::kill`.
//!
//! Drives a real, hermetic Neovim through `wolf_ffi_start`, with no mocks. While Neovim waits
//! for the window command after `<C-w>`, `request_close_tab()` and `request_unsaved()` answer
//! `3`, `mod close_tab_answer`'s and `mod unsaved_answer`'s `WAITING`, and `show_unsaved()`
//! answers `false`. Every value is a literal, because the Swift `CloseTabAnswer` and
//! `UnsavedAnswer` mirror the discriminants by value. `kill()` takes the core out as
//! `shutdown()` does, so the handle reads as dead and asks nothing.
//!
//! What `kill` does to Neovim, a force-kill that leaves its swap files, is wolf-core's
//! `swap_recovery.rs`'s question.

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{start_attached, KIND_CHAR};
use wolf_ffi::{FfiKeyEvent, WolfCoreHandle};

/// How long a poll waits for the bridge's answer to change. Mirrors `commands.rs`'s.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Poll cadence while waiting for an answer. Mirrors `commands.rs`'s.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// `mod kind`'s Escape discriminant.
const KIND_ESC: u8 = 2;

/// `mod liveness`'s `DEAD`, which a handle whose core is gone reports.
const LIVENESS_DEAD: u8 = 2;

/// A key event of `kind` and `ch`, with Ctrl as given and no other modifier.
fn key_event(kind: u8, ch: char, ctrl: bool) -> FfiKeyEvent {
    FfiKeyEvent {
        kind,
        ch: ch as u32,
        fnum: 0,
        ctrl,
        shift: false,
        alt: false,
        meta: false,
    }
}

/// Polls `ask` until it answers `want`, and panics after [`FLUSH_TIMEOUT`] with `desc` and the
/// last answer.
fn poll_answer(desc: &str, want: u8, ask: impl Fn() -> u8) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut got = ask();
    while got != want && Instant::now() < deadline {
        sleep(POLL_INTERVAL);
        got = ask();
    }
    assert_eq!(
        got, want,
        "timed out after {FLUSH_TIMEOUT:?} waiting for {desc}; the last answer was {got}"
    );
}

/// T7. While Neovim waits after `<C-w>`, both close asks answer `3` (`WAITING`) and
/// `show_unsaved()` answers `false`; after Escape the unmodified tab answers `2` (`CLEAN`).
#[test]
fn waiting_crosses_the_bridge_as_3() {
    let Some(_) = common::nvim_bin_or_skip() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle: WolfCoreHandle = start_attached(&tmp);

    handle.send_key(key_event(KIND_CHAR, 'w', true));
    poll_answer(
        "request_unsaved() to answer 3 (WAITING) after <C-w>. 2 throughout means the wait is not \
         seen and Neovim answered CLEAN; 0 means the ask was sent and timed out, or WAITING \
         crosses the bridge as NO_ANSWER",
        3,
        || handle.request_unsaved(),
    );

    let answer = handle.request_close_tab();
    assert_eq!(
        answer, 3,
        "request_close_tab() while Neovim waits after <C-w> must answer 3 (WAITING), so the \
         front-end keeps and raises the tab; 0 (NO_ANSWER) closes it unchecked, and 1 or 2 means \
         Neovim ran the check inside the wait"
    );
    assert!(
        !handle.show_unsaved(),
        "show_unsaved() while Neovim waits after <C-w> must answer false, sending nothing; true \
         means Neovim echoed a refusal inside the wait"
    );

    handle.send_key(key_event(KIND_ESC, '\0', false));
    poll_answer(
        "request_unsaved() to answer 2 (CLEAN) once Escape answers the wait",
        2,
        || handle.request_unsaved(),
    );

    handle.shutdown();
    drop(tmp);
}

/// T8. `kill()` takes the core out of the handle: `liveness()` reads `2` (`DEAD`) and
/// `request_unsaved()` answers `0` (`NO_ANSWER`).
#[test]
fn kill_takes_the_core_out() {
    let Some(_) = common::nvim_bin_or_skip() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(&tmp);
    assert_eq!(
        handle.liveness(),
        0,
        "premise: an attached handle must read 0 (ALIVE) before the kill"
    );

    handle.kill();
    assert_eq!(
        handle.liveness(),
        LIVENESS_DEAD,
        "after kill() the handle must read 2 (DEAD), its core gone; 0 means kill left the core \
         in the handle, so the tab's teardown leaves its Neovim running"
    );
    assert_eq!(
        handle.request_unsaved(),
        0,
        "after kill() request_unsaved() must answer 0 (NO_ANSWER), as for a gone core; 2 or 1 \
         means a Neovim still answered"
    );
    drop(tmp);
}

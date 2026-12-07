//! `FlushWaiter::wait_for_flush` against a real Neovim: the input its `send` closure queues ends
//! the wait even when that input's flushes have all landed before the wait first looks.

mod common;

use std::time::{Duration, Instant};

use common::{ch, poll_until, start_core_sized, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT};
use wolf_core::CursorShape;

/// A gap with no wake that this file takes for Neovim idle after its input.
///
/// It only establishes that premise: nothing in the test waits on it to pass. The input's own
/// flushes land within milliseconds, and `init.lua`'s `CursorHoldI` `checktime` fires only after
/// Neovim's default `updatetime`, unmeasured here but well past this gap.
const QUIET: Duration = Duration::from_millis(300);

/// `send` enters insert mode and returns only once that input's frame is published and every
/// wake it caused is drained, so by the time the wait looks, the flush it waits for has landed
/// and no wake is queued for it.
///
/// A wait that reads its baseline after `send` takes the landed `seq` for its baseline. It then
/// either returns on a later, unrelated flush, which leaves `seq` past `landed`, or sees none and
/// panics with its own timeout. A wait that blocks on a wake before it checks `seq` panics with
/// the same timeout, because `send` left no wake queued.
#[test]
fn a_flush_that_lands_inside_send_ends_the_wait() {
    let (core, waiter) = start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);

    let mut landed = None;
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        let before = core.read_snapshot().seq;
        core.send_input(ch('i'));
        // The same insert-mode check as `input_keys.rs`: a mode name or a vertical-bar cursor.
        poll_until(
            &waiter,
            "after 'i', the selected ModeInfo (name, shape) to denote insert mode",
            || {
                let s = core.read_snapshot();
                s.mode_infos
                    .get(s.cursor.mode_idx)
                    .map(|m| (m.name.clone(), m.shape))
            },
            |mode| {
                mode.as_ref().is_some_and(|(name, shape)| {
                    name.to_lowercase().contains("insert") || matches!(shape, CursorShape::Vertical)
                })
            },
        );
        let deadline = Instant::now() + FLUSH_TIMEOUT;
        while waiter.wait_for_wake(QUIET) {
            assert!(
                Instant::now() < deadline,
                "wakes kept arriving at least every {QUIET:?} for {FLUSH_TIMEOUT:?} after 'i': \
                 Neovim never went idle, so the test's premise that every flush of its input \
                 lands inside `send` cannot be set up"
            );
        }
        let seq = core.read_snapshot().seq;
        assert!(
            seq > before,
            "seq is {seq} once 'i' showed insert mode, against {before} before it was sent: \
             the mode change was published without a flush, so `send` holds no flush to wait for"
        );
        landed = Some(seq);
    });

    let landed = landed.expect("wait_for_flush returned without running `send`");
    let after = core.read_snapshot().seq;
    assert_eq!(
        after, landed,
        "wait_for_flush returned at seq {after}, but `send` left Neovim idle at seq {landed} with \
         its input's flushes landed: the wait did not return on those flushes, and waited on for \
         a later one"
    );

    core.shutdown().expect("shutdown should be Ok");
}

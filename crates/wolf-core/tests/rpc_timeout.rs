//! Integration test for the central RPC-timeout chokepoint (effort (a)).
//!
//! This drives a REAL, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by
//! `common::require_nvim_bin`) — no mocks, per the project's real-nvim policy. It
//! reproduces the beach-ball hang deterministically by WEDGING the captive nvim
//! and proves that the interactive synchronous RPCs return a bounded fallback
//! instead of parking the caller forever.
//!
//! The mechanism under test: `WolfCore` resolves `WOLF_RPC_TIMEOUT_MS` once at
//! `WolfCore::start` into a `Duration` field and routes each interactive
//! `runtime.block_on(self.nvim.<rpc>())` through `block_on_rpc_until`, the
//! chokepoint every blocking query runs through, which bounds the future with
//! `tokio::time::timeout`. When nvim is wedged and never
//! replies, the timeout elapses and the method degrades to its documented
//! fallback (an empty list for `list_buffers`).
//!
//! NOTE: `start_file_search` -> `resolve_search_root` is now OUT-OF-BAND — it
//! reads the tracked `live_cwd()` cell instead of issuing a `current_dir` RPC — so
//! it issues no blocking query at all. Its promptness while wedged is therefore
//! trivial (there is no RPC to block on), but we still time it below as a cheap
//! regression guard. `list_buffers` (a blocking query of `getbufinfo`) is the
//! live demonstration of the RPC-timeout chokepoint in this test.
//!
//! ## Timing / coalescing race (READ BEFORE TIGHTENING ANYTHING)
//!
//! The wedge is delivered through the ordered input pump, which coalesces a burst
//! and applies it asynchronously on a tokio worker (an 8ms settle + one
//! `nvim_input`), while `nvim` executes the queued `:lua vim.uv.sleep(..)` on its
//! own main loop. So there is an inherent race between "nvim has actually started
//! sleeping" and "the test issues the RPC". We defend against it with a wall-clock
//! settle after wedging (so nvim is reliably busy) and a wedge sleep MANY times
//! the RPC timeout (so nvim is still busy when BOTH RPCs land). The load-bearing
//! assertion is the BOUND: each call returns in `< 2s` (>> the 200ms timeout, and
//! << the ~24s real hang the crash report captured).
//!
//! If this ever proves flaky, the fix is to WIDEN the wedge sleep and/or the
//! return bound, NEVER to tighten them: a tighter bound re-introduces the exact
//! race this test exists to pin. The finite `vim.uv.sleep` (NOT `while true do
//! end`) is deliberate so nvim RECOVERS on its own and teardown/`shutdown` do not
//! block.
//!
//! ## A timed-out check sends nothing
//!
//! [`a_timed_out_close_check_sends_nothing_once_nvim_is_free`] pins the chokepoint's shared
//! budget: `block_on_rpc_until` probes `nvim_get_mode` first, and a probe answered past the budget
//! sends no call. A `wolf_close_tab` left queued behind the wedge would still run once nvim is
//! free, and notify `close_tab` after the caller has had its `NoAnswer` and acted on it.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{poll_until, settle_for};
use wolf_core::{CloseTabAnswer, Command, Key, UnsavedAnswer, WakeFn};

/// Small, deterministic RPC timeout for the wedged core (milliseconds, as the env
/// var is read as a string). Large enough to clear real sub-ms round-trips, small
/// enough that two timeouts still finish well within [`RETURN_BOUND`].
const RPC_TIMEOUT_MS: &str = "200";

/// How long the test thread waits after feeding the wedge before issuing the
/// bounded RPCs, so nvim has reliably STARTED executing the `vim.uv.sleep` (past
/// the input pump's coalesce + apply hop) and the RPCs land while it is busy.
const WEDGE_SETTLE: Duration = Duration::from_millis(200);

/// Upper bound each bounded RPC must return within while nvim is wedged. Set well
/// above the 200ms timeout (plus a couple of timeouts back-to-back) and far below
/// the multi-second real hang, so it proves the bound without racing it.
const RETURN_BOUND: Duration = Duration::from_secs(2);

/// A no-op wake: the file-search handle is dropped immediately; this test only
/// measures how long `start_file_search` (i.e. `resolve_search_root`) BLOCKS.
fn noop_wake() -> WakeFn {
    Arc::new(|| {})
}

/// The wedged captive nvim does not stall the interactive picker path: both
/// `start_file_search` and `list_buffers` return promptly inside a finite
/// `vim.uv.sleep`.
///
/// `list_buffers` (a blocking query of `getbufinfo`) is the live RPC-timeout
/// demonstration: it is asserted to return `< RETURN_BOUND` AND to degrade to its
/// empty fallback, showing the timeout mapped onto the documented no-op value. A
/// live Neovim always lists its startup buffer, so the empty list is the fallback's. `start_file_search` -> `resolve_search_root` is now OUT-OF-BAND (a
/// `live_cwd()` read, NO RPC), so its `< RETURN_BOUND` assertion is trivially
/// satisfied — kept as a cheap regression guard that the picker path never
/// reintroduces a blocking getcwd.
#[test]
fn start_file_search_returns_within_timeout_while_wedged() {
    // Set before the core starts, since WolfCore::start reads it once. This is its own test binary,
    // so the env var is isolated to this process.
    std::env::set_var("WOLF_RPC_TIMEOUT_MS", RPC_TIMEOUT_MS);

    let (core, _waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // Wedge nvim with a finite `vim.uv.sleep` many times the RPC timeout. Do not wait_for_flush:
    // the RPCs below must land while nvim is parked, and a flush only arrives once it recovers.
    core.send_input(common::ch(':'));
    common::type_str(&core, "lua vim.uv.sleep(1500)");
    core.send_input(common::key(Key::Enter));

    // Let nvim actually enter the sleep before issuing the bounded RPCs.
    std::thread::sleep(WEDGE_SETTLE);

    // resolve_search_root is an out-of-band live_cwd() read with no RPC, so this returns promptly;
    // it guards against the picker path reintroducing a blocking getcwd.
    let start = Instant::now();
    let search = core.start_file_search(noop_wake());
    let elapsed_search = start.elapsed();
    drop(search);

    assert!(
        elapsed_search < RETURN_BOUND,
        "start_file_search must return within {RETURN_BOUND:?} while nvim is wedged \
         (out-of-band live_cwd() read, not a blocking getcwd RPC); took {elapsed_search:?}"
    );

    // list_buffers blocks on getbufinfo; the timeout degrades it to the documented empty fallback.
    let start = Instant::now();
    let buffers = core.list_buffers();
    let elapsed_buffers = start.elapsed();

    assert!(
        elapsed_buffers < RETURN_BOUND,
        "list_buffers must return within {RETURN_BOUND:?} while nvim is wedged; \
         took {elapsed_buffers:?}"
    );
    assert!(
        buffers.is_empty(),
        "list_buffers must degrade to its empty fallback on RPC timeout while wedged, but it \
         listed {buffers:?} after {elapsed_buffers:?}: nvim answered, so the wedge had not \
         started or had already ended"
    );

    // Record the measured bounds so a passing run still proves the numbers.
    eprintln!(
        "rpc_timeout: start_file_search={elapsed_search:?}, list_buffers={elapsed_buffers:?} \
         (timeout={RPC_TIMEOUT_MS}ms, bound={RETURN_BOUND:?})"
    );

    // nvim's finite sleep has (or soon will) elapsed, so it recovers on its own and
    // this shutdown does not block.
    core.shutdown().expect("shutdown should be Ok");
}

/// How long the T4 case drains once nvim is free before it asserts nothing was queued to
/// close, long enough for a call held back by the wedge to have run and notified `close_tab`.
const FREE_SETTLE: Duration = Duration::from_millis(500);

/// T4. A Close Tab check that times out against a wedged nvim answers `NoAnswer` within the
/// bound, and once nvim is free nothing notifies `close_tab`: the check was never sent.
///
/// The core's startup buffer is unmodified, so a `wolf_close_tab` that did reach nvim would
/// answer by notifying `close_tab`, which the drain would show.
#[test]
fn a_timed_out_close_check_sends_nothing_once_nvim_is_free() {
    // Read once at start; the other case in this binary sets the same value.
    std::env::set_var("WOLF_RPC_TIMEOUT_MS", RPC_TIMEOUT_MS);

    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let _ = core.drain_commands();

    core.send_input(common::ch(':'));
    common::type_str(&core, "lua vim.uv.sleep(1500)");
    core.send_input(common::key(Key::Enter));
    std::thread::sleep(WEDGE_SETTLE);

    let start = Instant::now();
    let answer = core.request_close_tab();
    let took = start.elapsed();
    assert_eq!(
        answer,
        CloseTabAnswer::NoAnswer,
        "request_close_tab() against a wedged nvim must time out to NoAnswer; Closing or Refused \
         means nvim answered, so the wedge had not started and this case proves nothing"
    );
    assert!(
        took < RETURN_BOUND,
        "request_close_tab() must return within {RETURN_BOUND:?} while nvim is wedged; took \
         {took:?}"
    );

    // A NotResponding core asks no close question, so an answered query clears the stall first.
    // Only an answer lists the startup buffer: the timeout's fallback is empty.
    poll_until(
        &waiter,
        "list_buffers() to list the startup buffer once the wedge ends",
        || core.list_buffers(),
        |buffers| !buffers.is_empty(),
    );
    assert_eq!(
        core.request_unsaved(),
        UnsavedAnswer::Clean,
        "request_unsaved() must ask Neovim once an answered query has cleared the stall, and its \
         startup buffer is unmodified; liveness reads {:?}",
        core.liveness()
    );
    settle_for(&waiter, FREE_SETTLE);
    let drained = core.drain_commands();
    assert!(
        !drained.contains(&Command::CloseTab),
        "once nvim is free nothing may notify close_tab; got {drained:?}. A CloseTab means the \
         timed-out check's call was still sent, behind the wedge, and ran once nvim woke"
    );

    core.shutdown().expect("shutdown should be Ok");
}

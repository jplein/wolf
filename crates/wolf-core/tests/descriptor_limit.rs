//! Integration test of the descriptor limit `WolfCore::start` raises: a process whose soft
//! `RLIMIT_NOFILE` is as low as the one launchd gives a macOS app runs with a higher one once a
//! core has started.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`).
//!
//! ## Why this lives in its own binary
//!
//! The test lowers the process-wide soft limit before its core starts, and `start` raises it
//! once per process. libtest runs a binary's tests on parallel threads of one process, so a
//! neighbour's core could raise the limit first, or run under the lowered one.
//!
//! ## Premises about the components
//!
//! - An unprivileged process may lower its soft limit and raise it again up to the hard limit,
//!   on both platforms. The test asserts that its own lowering took.
//! - The hard limit of a test process is above [`LOWERED_SOFT_LIMIT`], so a raise has room. The
//!   test panics rather than passing when it is not.

mod common;

use std::io;

/// The soft limit the test lowers to: `launchctl limit maxfiles`'s soft value on macOS, the one
/// an app launchd starts runs under.
const LOWERED_SOFT_LIMIT: libc::rlim_t = 256;

/// The process's `RLIMIT_NOFILE`.
fn descriptor_limit() -> libc::rlimit {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid `rlimit` for the call to write.
    let rc = unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
    assert_eq!(
        rc,
        0,
        "getrlimit(RLIMIT_NOFILE) failed: {}",
        io::Error::last_os_error()
    );
    limit
}

/// `start` raises a soft descriptor limit of [`LOWERED_SOFT_LIMIT`], to at most the hard limit.
#[test]
fn start_raises_a_low_soft_descriptor_limit() {
    let before = descriptor_limit();
    assert!(
        before.rlim_max > LOWERED_SOFT_LIMIT,
        "the hard RLIMIT_NOFILE is {}, not above {LOWERED_SOFT_LIMIT}, so no raise from \
         {LOWERED_SOFT_LIMIT} could be seen; the host must allow a higher hard limit",
        before.rlim_max
    );
    let lowered = libc::rlimit {
        rlim_cur: LOWERED_SOFT_LIMIT,
        rlim_max: before.rlim_max,
    };
    // SAFETY: `lowered` is a valid `rlimit` for the call to read.
    let rc = unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &lowered) };
    assert_eq!(
        rc,
        0,
        "lowering the soft RLIMIT_NOFILE to {LOWERED_SOFT_LIMIT} failed: {}",
        io::Error::last_os_error()
    );
    assert_eq!(
        descriptor_limit().rlim_cur,
        LOWERED_SOFT_LIMIT,
        "the soft RLIMIT_NOFILE must read back as {LOWERED_SOFT_LIMIT} after the test lowered \
         it, or a higher value after start proves nothing"
    );

    let (core, _waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let after = descriptor_limit();
    core.shutdown().expect("shutdown should be Ok");

    assert!(
        after.rlim_cur > LOWERED_SOFT_LIMIT,
        "after WolfCore::start the soft RLIMIT_NOFILE must be above the {LOWERED_SOFT_LIMIT} it \
         started under; it is {}, so start does not raise the limit, and a macOS app keeps \
         launchd's",
        after.rlim_cur
    );
    assert!(
        after.rlim_cur <= after.rlim_max,
        "the soft RLIMIT_NOFILE after start ({}) must not exceed the hard limit ({})",
        after.rlim_cur,
        after.rlim_max
    );
}

//! The cap on the tests a real-Neovim test binary runs at once: the binary runs no more of its
//! tests at once than `RUST_TEST_THREADS` allows, which `wolf_nvim_test` sets under Bazel and the
//! root `.cargo/config.toml` under Cargo.
//!
//! It is a `wolf_nvim_test` though it starts no Neovim, because the cap it checks is that
//! macro's.

mod common;

use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// The variable libtest reads its thread count from when no `--test-threads` is given.
const THREADS_ENV: &str = "RUST_TEST_THREADS";

/// How long a probe waits for more probes than the cap to run beside it.
///
/// Under the cap no more than the cap can run at once, so every probe waits this long and the
/// check passes whatever the timing. Without it, libtest starts more probes than the cap within
/// this gap, and they all leave as soon as one too many has arrived.
const OVERLAP_WAIT: Duration = Duration::from_millis(500);

/// The probes running now, and the most that have run at once.
struct Overlap {
    running: usize,
    peak: usize,
}

static OVERLAP: Mutex<Overlap> = Mutex::new(Overlap {
    running: 0,
    peak: 0,
});

/// Notified whenever a probe enters or leaves.
static OVERLAP_CHANGED: Condvar = Condvar::new();

/// Defines one `#[test]` per name, each running [`overlap_within_cap`], and [`PROBES`] as their
/// count.
macro_rules! probes {
    ($($name:ident),* $(,)?) => {
        /// The probes this file defines.
        const PROBES: usize = [$(stringify!($name)),*].len();

        $(
            #[test]
            fn $name() {
                overlap_within_cap();
            }
        )*
    };
}

probes!(
    probe_00, probe_01, probe_02, probe_03, probe_04, probe_05, probe_06, probe_07, probe_08,
    probe_09, probe_10, probe_11, probe_12, probe_13, probe_14, probe_15, probe_16,
);

/// The cap in this binary's environment, panicking when it is unset or not a positive integer.
fn rust_test_threads() -> usize {
    let raw = std::env::var(THREADS_ENV).unwrap_or_else(|e| {
        panic!(
            "{THREADS_ENV} is not set in this test binary's environment ({e}): the runner's cap \
             on the tests run at once did not reach the binary, so libtest runs one per CPU"
        )
    });
    match raw.trim().parse::<usize>() {
        Ok(cap) if cap > 0 => cap,
        _ => panic!(
            "{THREADS_ENV} is {raw:?}, not a positive integer: the runner's cap on the tests run \
             at once did not reach the binary as a thread count"
        ),
    }
}

/// Enters, waits up to [`OVERLAP_WAIT`] for more probes than the cap to be inside at once,
/// leaves, and asserts that the most ever inside at once is within the cap.
fn overlap_within_cap() {
    let cap = rust_test_threads();
    assert!(
        PROBES > cap,
        "{PROBES} probes against a {THREADS_ENV} of {cap}: no more than {PROBES} can overlap \
         whether the cap holds or not, so the probes cannot tell; the file needs more than {cap}"
    );

    let mut state = OVERLAP.lock().unwrap_or_else(|e| e.into_inner());
    state.running += 1;
    state.peak = state.peak.max(state.running);
    OVERLAP_CHANGED.notify_all();
    let (mut state, _) = OVERLAP_CHANGED
        .wait_timeout_while(state, OVERLAP_WAIT, |s| s.running <= cap)
        .unwrap_or_else(|e| e.into_inner());
    state.running -= 1;
    let peak = state.peak;
    OVERLAP_CHANGED.notify_all();
    drop(state);

    assert!(
        peak <= cap,
        "{peak} probes ran at once against a {THREADS_ENV} of {cap}: the binary ran more of its \
         tests at once than the cap allows"
    );
}

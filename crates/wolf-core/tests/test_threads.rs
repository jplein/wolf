//! The cap on the tests a real-Neovim test binary runs at once: the binary runs no more of its
//! tests at once than `RUST_TEST_THREADS` allows, which `wolf_nvim_test` sets under Bazel and the
//! root `.cargo/config.toml` under Cargo.
//!
//! Under `cargo nextest run` every test is a process of its own, so a probe never sees another
//! beside it and the overlap check could not fail. There the probes check instead that the run's
//! own thread count, `NEXTEST_TEST_THREADS`, is no higher than the cap, which bounds the tests at
//! once across every binary of the run, as `.config/nextest.toml`'s `test-threads` sets it.
//!
//! It is a `wolf_nvim_test` though it starts no Neovim, because the cap it checks is that
//! macro's.

mod common;

use std::env::VarError;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// The variable libtest reads its thread count from when no `--test-threads` is given.
const THREADS_ENV: &str = "RUST_TEST_THREADS";

/// The variable nextest sets in every test process to the way it runs tests, unset outside it.
const EXECUTION_MODE_ENV: &str = "NEXTEST_EXECUTION_MODE";

/// The [`EXECUTION_MODE_ENV`] value of a run that gives each test a process of its own.
const PROCESS_PER_TEST: &str = "process-per-test";

/// The variable nextest sets in every test process to the most tests its run starts at once.
const NEXTEST_THREADS_ENV: &str = "NEXTEST_TEST_THREADS";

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

/// Defines one `#[test]` per name, each running [`within_cap`], and [`PROBES`] as their count.
macro_rules! probes {
    ($($name:ident),* $(,)?) => {
        /// The probes this file defines.
        const PROBES: usize = [$(stringify!($name)),*].len();

        $(
            #[test]
            fn $name() {
                within_cap();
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

/// Reads the cap, asserts that the probes outnumber it, and checks it the way the runner allows:
/// [`overlap_within_cap`] when the binary's tests share a process, as under libtest, and
/// [`nextest_threads_within_cap`] under nextest's process per test.
fn within_cap() {
    let cap = rust_test_threads();
    assert!(
        PROBES > cap,
        "{PROBES} probes against a {THREADS_ENV} of {cap}: under libtest no more than {PROBES} \
         can overlap whether the cap holds or not, so the probes cannot tell; the cap must stay \
         below {PROBES}, or the file needs more than {cap} probes"
    );

    match std::env::var(EXECUTION_MODE_ENV) {
        Err(VarError::NotPresent) => overlap_within_cap(cap),
        Ok(mode) if mode == PROCESS_PER_TEST => nextest_threads_within_cap(cap),
        Ok(mode) => panic!(
            "{EXECUTION_MODE_ENV} is {mode:?}, neither unset nor {PROCESS_PER_TEST:?}: a runner \
             whose tests may share a process needs the overlap check, which this file runs only \
             when the variable is unset"
        ),
        Err(VarError::NotUnicode(raw)) => panic!(
            "{EXECUTION_MODE_ENV} is {raw:?}, not Unicode: the file cannot tell which runner \
             started it, so it cannot tell which check applies"
        ),
    }
}

/// Enters, waits up to [`OVERLAP_WAIT`] for more probes than the cap to be inside at once,
/// leaves, and asserts that the most ever inside at once is within the cap.
fn overlap_within_cap(cap: usize) {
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

/// Asserts that the most tests the nextest run starts at once, [`NEXTEST_THREADS_ENV`], is a
/// positive integer within the cap.
fn nextest_threads_within_cap(cap: usize) {
    let raw = std::env::var(NEXTEST_THREADS_ENV).unwrap_or_else(|e| {
        panic!(
            "{EXECUTION_MODE_ENV} is {PROCESS_PER_TEST:?} but {NEXTEST_THREADS_ENV} is not \
             readable ({e}): nextest named no count of the tests it runs at once, so the run's \
             bound cannot be checked"
        )
    });
    let threads = match raw.trim().parse::<usize>() {
        Ok(threads) if threads > 0 => threads,
        _ => panic!(
            "{NEXTEST_THREADS_ENV} is {raw:?}, not a positive integer: nextest named no count \
             of the tests it runs at once, so the run's bound cannot be checked"
        ),
    };
    assert!(
        threads <= cap,
        "nextest runs {threads} tests at once ({NEXTEST_THREADS_ENV}) against a {THREADS_ENV} \
         of {cap}: the run starts more tests at once, across every binary, than the cap allows. \
         `.config/nextest.toml`'s `test-threads`, a `-j` or an exported {NEXTEST_THREADS_ENV} \
         sets that count"
    );
}

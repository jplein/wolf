//! Guard: a wolf-ffi real-nvim test that finds no pinned Neovim fails, unless the opt-out is set.
//!
//! A test that returns as a pass with no Neovim to drive reads as coverage while it ran nothing,
//! so `common::nvim_bin_or_skip` panics when neither an absolute `WOLF_NVIM_BIN` nor the staged
//! `WOLF_TEST_NVIM_DIR` tree resolves. Only [`common::NVIM_SKIP_ENV`] set to `1` turns that into
//! the loud skip its banner announces.
//!
//! This target stages a Neovim, the helper caches its resolution once per process, and the
//! variables it reads are process-wide, so neither outcome can be reached in this process. Each
//! visible test re-executes this binary to run the `#[ignore]`d [`no_nvim_payload`] in a fresh
//! process with both Neovim variables removed and the opt-out removed or set, then judges the
//! child's exit status and output. Run where a Neovim resolves, the payload just returns.

mod common;

use std::process::{Command, Output};

/// The ignored payload each test re-executes this binary to run.
const PAYLOAD: &str = "no_nvim_payload";

/// The first line of the banner `nvim_bin_or_skip` prints when it skips.
const SKIP_BANNER: &str = "SKIP: no pinned Neovim available.";

/// What libtest prints for a run of one test that passed.
const ONE_PASSED: &str = "test result: ok. 1 passed;";

/// What libtest prints for a run of one test that failed.
const ONE_FAILED: &str = "test result: FAILED. 0 passed; 1 failed;";

/// Calls the funnel as every real-nvim test here does, with whatever the environment holds.
#[test]
#[ignore = "re-executed by the tests below with no Neovim in its environment"]
fn no_nvim_payload() {
    let Some(_) = common::nvim_bin_or_skip() else {
        return;
    };
}

/// Re-runs this binary on [`PAYLOAD`] with no Neovim variable, and the opt-out set to `1` when
/// `allow_skip`, else removed.
fn run_payload_without_nvim(allow_skip: bool) -> Output {
    let exe = std::env::current_exe().expect("failed to resolve this test binary's path");
    let mut cmd = Command::new(exe);
    cmd.args([
        PAYLOAD,
        "--exact",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ])
    .env_remove("WOLF_NVIM_BIN")
    .env_remove("WOLF_TEST_NVIM_DIR")
    .env_remove(common::NVIM_SKIP_ENV);
    if allow_skip {
        cmd.env(common::NVIM_SKIP_ENV, "1");
    }
    cmd.output()
        .unwrap_or_else(|e| panic!("failed to re-execute the test binary for {PAYLOAD}: {e}"))
}

#[test]
fn a_test_that_finds_no_nvim_fails() {
    let out = run_payload_without_nvim(false);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert!(
        !out.status.success(),
        "a test that found no Neovim exited successfully, so a host without one passes the suite \
         having driven nothing. A skip banner in stderr means the funnel skipped without \
         {opt_out}=1; no banner means it found a Neovim the child should not see, or {PAYLOAD} \
         no longer names an ignored test here.\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        opt_out = common::NVIM_SKIP_ENV,
    );
    assert!(
        stdout.contains(ONE_FAILED),
        "the child did not report exactly one failed test, so its failure is not {PAYLOAD}'s own: \
         it crashed or its arguments were refused before the test ran.\n--- stdout ---\n{stdout}\n\
         --- stderr ---\n{stderr}"
    );
    assert!(
        stdout.contains(common::NVIM_SKIP_ENV) || stderr.contains(common::NVIM_SKIP_ENV),
        "{PAYLOAD} failed, but its output never names the opt-out {opt_out}: it failed somewhere \
         other than the funnel's missing-Neovim panic, or that panic no longer says how to opt \
         out.\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        opt_out = common::NVIM_SKIP_ENV,
    );
    assert!(
        !stderr.contains(SKIP_BANNER),
        "the funnel printed its skip banner without {opt_out}=1 and then failed: the failure must \
         replace the skip, not follow it.\n--- stderr ---\n{stderr}",
        opt_out = common::NVIM_SKIP_ENV,
    );
}

#[test]
fn the_opt_out_turns_a_missing_nvim_into_a_skip() {
    let out = run_payload_without_nvim(true);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert!(
        out.status.success() && stdout.contains(ONE_PASSED),
        "with {opt_out}=1 a test that found no Neovim must pass as a skip (status {status}, \
         exactly one passed: {ran_one}). A failed status means the funnel ignores the opt-out; \
         a success with no passed test means {PAYLOAD} no longer names an ignored test here.\n\
         --- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        opt_out = common::NVIM_SKIP_ENV,
        status = out.status,
        ran_one = stdout.contains(ONE_PASSED),
    );
    assert!(
        stderr.contains(SKIP_BANNER),
        "the child passed without the skip banner `{SKIP_BANNER}`: either it found a Neovim the \
         child should not see, so nothing here was a skip, or the skip is silent and a host \
         without Neovim cannot tell it from coverage.\n--- stderr ---\n{stderr}"
    );
}

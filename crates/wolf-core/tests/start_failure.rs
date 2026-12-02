//! Real-Neovim tests of a start and a restart that cannot finish. `WolfCore::start` and
//! `WolfCore::restart_nvim` run Neovim's attach and setup within a time limit, which
//! `WOLF_START_TIMEOUT_MS` sets, and a Neovim whose start fails, by a failed step or by the time
//! limit, is killed and reaped before the error returns. So it neither keeps running nor marks a
//! later Neovim of its tab `Dead` when it exits.
//!
//! The failures come from the user's `runtime_user/init_user.lua`, which `init.lua` sources last:
//! one that never returns, and one that replaces `wolf_setup_terminals`, the global the last
//! setup step calls, with a function that raises. Each first writes its Neovim's pid to a file,
//! which is how a test finds the process to check, and how its [`KillGuard`] ends a leftover so a
//! failing run leaves no Neovim spinning.
//!
//! State-dir strategy, as in `runtime_user.rs`: each test holds the file-local [`ENV_LOCK`] for
//! its whole body and `set_var`s `WOLF_STATE_DIR` to its own tempdir, never removing it. A test
//! that sets `WOLF_START_TIMEOUT_MS` removes it before the lock drops.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::Duration;

use common::{
    config_in, fresh_cwd, pid_alive, poll_until, probe_values, self_sigkill, settle_for,
    start_core_at, wake_channel, DEFAULT_COLS, DEFAULT_ROWS,
};
use wolf_core::nvim::NvimError;
use wolf_core::{CoreError, Liveness, WolfCore};

/// Serializes the tests in this binary: each mutates the process-global `WOLF_STATE_DIR`, and
/// one `WOLF_START_TIMEOUT_MS`.
static ENV_LOCK: Mutex<()> = Mutex::new(());

/// The variable that overrides the start time limit, in milliseconds.
const START_TIMEOUT_ENV: &str = "WOLF_START_TIMEOUT_MS";

/// The start time limit [`a_start_that_hangs_in_init_user_lua_fails_within_its_budget`] sets.
///
/// It must outlast Neovim's way to `init_user.lua`, or the limit ends the start before the hang
/// and the pid precondition fails. Widen it, never tighten it.
const TEST_START_TIMEOUT_MS: u64 = 5000;

/// How long a hung start may take to return: the time limit, then the kill's own bounded waits
/// for the child and its supervisor, with room to spare.
const RETURN_BOUND: Duration = Duration::from_secs(30);

/// How long to let a killed leftover Neovim's supervisor see its exit before liveness is read.
const SUPERVISOR_SETTLE: Duration = Duration::from_secs(2);

/// The error the failing `wolf_setup_terminals` raises.
const SETUP_ERROR: &str = "start_failure: a failing setup step";

/// Creates a fresh state tempdir and points `WOLF_STATE_DIR` at it. The caller must hold
/// [`ENV_LOCK`] and keep the returned guard alive for the test body.
fn fresh_state_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("failed to create the temp state dir");
    std::env::set_var("WOLF_STATE_DIR", dir.path());
    dir
}

/// Writes `body` as `<state>/runtime_user/init_user.lua`. A non-empty `runtime_user/` is never
/// seeded over, so the file is the one Neovim sources.
fn write_user_init(state: &Path, body: &str) {
    let dir = state.join("runtime_user");
    std::fs::create_dir_all(&dir).expect("failed to create the runtime_user dir");
    std::fs::write(dir.join("init_user.lua"), body).expect("failed to write init_user.lua");
}

/// The Lua line that writes the sourcing Neovim's pid to `pidfile`.
fn pid_line(pidfile: &Path) -> String {
    format!(
        "vim.fn.writefile({{ tostring(vim.fn.getpid()) }}, \"{}\")",
        pidfile.display()
    )
}

/// The pid `pidfile` holds, or `None` when it holds none.
fn read_pid(pidfile: &Path) -> Option<u32> {
    std::fs::read_to_string(pidfile).ok()?.trim().parse().ok()
}

/// Sends `pid` SIGKILL.
fn sigkill(pid: u32) {
    let _ = std::process::Command::new("/bin/sh")
        .args(["-c", &format!("kill -9 {pid} 2>/dev/null")])
        .status();
}

/// SIGKILLs the Neovim whose pid `pidfile` holds, when it is still there, as the test ends. A
/// failing run's leftover then stops spinning, which also unblocks a start still waiting on it.
struct KillGuard {
    pidfile: PathBuf,
}

impl Drop for KillGuard {
    fn drop(&mut self) {
        if let Some(pid) = read_pid(&self.pidfile) {
            if pid_alive(pid) {
                sigkill(pid);
            }
        }
    }
}

/// Sets an environment variable for its own lifetime, and removes it when dropped.
struct EnvVar(&'static str);

impl EnvVar {
    fn set(name: &'static str, value: &str) -> EnvVar {
        std::env::set_var(name, value);
        EnvVar(name)
    }
}

impl Drop for EnvVar {
    fn drop(&mut self) {
        std::env::remove_var(self.0);
    }
}

/// A start whose `init_user.lua` never returns fails with `StartTimeout` once the time limit
/// elapses, and its Neovim is killed and reaped by the time `start` returns.
///
/// `start` runs on a thread of its own, so a start that never returns fails the test at
/// [`RETURN_BOUND`] instead of hanging it. The thread shuts down a core that started, and sends
/// back only the result, so `WolfCore` need not be `Send`.
#[test]
fn a_start_that_hangs_in_init_user_lua_fails_within_its_budget() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let state = fresh_state_dir();
    let pidfile = state.path().join("hung.pid");
    write_user_init(
        state.path(),
        &format!("{}\nwhile true do end\n", pid_line(&pidfile)),
    );
    let _kill = KillGuard {
        pidfile: pidfile.clone(),
    };
    let _timeout = EnvVar::set(START_TIMEOUT_ENV, &TEST_START_TIMEOUT_MS.to_string());

    let cfg = config_in(fresh_cwd(), DEFAULT_COLS, DEFAULT_ROWS);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (wake, _waiter) = wake_channel();
        let result = WolfCore::start(cfg, wake).and_then(WolfCore::shutdown);
        let _ = tx.send(result);
    });

    let result = match rx.recv_timeout(RETURN_BOUND) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => panic!(
            "WolfCore::start must return within {RETURN_BOUND:?} when init_user.lua never \
             returns and the time limit is {TEST_START_TIMEOUT_MS} ms; it is still blocked, so \
             nothing bounds Neovim's attach and setup"
        ),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            panic!("the thread running WolfCore::start panicked before sending its result")
        }
    };
    assert!(
        matches!(result, Err(CoreError::Nvim(NvimError::StartTimeout(_)))),
        "a start that hangs in init_user.lua must fail with NvimError::StartTimeout; got \
         {result:?}. Ok means the start finished, so the user file did not hang it; another error \
         means a step failed before the time limit, or the timeout's error is another variant"
    );
    let pid = read_pid(&pidfile).unwrap_or_else(|| {
        panic!(
            "precondition: init_user.lua must write Neovim's pid to {} before its loop; no pid \
             means Neovim never reached the user file within {TEST_START_TIMEOUT_MS} ms, so the \
             timeout was not the hang's",
            pidfile.display()
        )
    });
    assert!(
        !pid_alive(pid),
        "the Neovim of a start that timed out, pid {pid}, must be killed and reaped by the time \
         start returns; it is still there, spinning or a zombie, so the error path dropped it \
         without the kill, or killed it without the wait"
    );
}

/// A restart whose setup fails kills its half-built Neovim, which then cannot mark the next
/// restart's healthy Neovim `Dead` when it exits.
///
/// The leftover's exit is what the test brings about: when the failed restart left a Neovim
/// running, the test SIGKILLs it after the next restart, as its own exit would come later.
#[test]
fn a_restart_whose_setup_fails_leaves_no_neovim_behind() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let state = fresh_state_dir();
    std::env::remove_var(START_TIMEOUT_ENV);
    let pidfile = state.path().join("failed.pid");
    let _kill = KillGuard {
        pidfile: pidfile.clone(),
    };

    let (core, waiter) = start_core_at(fresh_cwd());
    self_sigkill(&core);
    poll_until(
        &waiter,
        "liveness() to become Dead after the self-SIGKILL",
        || core.liveness(),
        |l| *l == Liveness::Dead,
    );

    write_user_init(
        state.path(),
        &format!(
            "{}\n_G.wolf_setup_terminals = function() error(\"{SETUP_ERROR}\") end\n",
            pid_line(&pidfile)
        ),
    );
    let failed = core.restart_nvim();
    assert!(
        failed.is_err(),
        "precondition: a restart whose wolf_setup_terminals raises must fail; got {failed:?}, \
         so init_user.lua no longer replaces the global the last setup step calls"
    );
    let pid = read_pid(&pidfile).unwrap_or_else(|| {
        panic!(
            "precondition: the failed restart's init_user.lua must write its pid to {}",
            pidfile.display()
        )
    });
    let left = pid_alive(pid);

    write_user_init(state.path(), "");
    let restarted = core.restart_nvim();
    assert!(
        matches!(restarted, Ok(true)),
        "a restart after a failed one must respawn Neovim (Ok(true)); got {restarted:?}"
    );
    if left {
        sigkill(pid);
    }
    settle_for(&waiter, SUPERVISOR_SETTLE);

    assert_eq!(
        core.liveness(),
        Liveness::Alive,
        "the replacement Neovim must stay Alive. Dead means the failed restart's Neovim, pid \
         {pid}, was left with a live supervisor, which marked the tab Dead when it exited"
    );
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    assert_eq!(
        probe_values(&core, &["1 + 1"], &probe_dir.path().join("alive.txt")),
        ["2"],
        "the replacement Neovim must answer"
    );
    assert!(
        !left,
        "the failed restart's Neovim, pid {pid}, must be killed and reaped before restart_nvim \
         returns its error; it was still there, so the error path dropped it without the kill"
    );

    core.shutdown().expect("shutdown should be Ok");
}

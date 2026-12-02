//! Integration test of the size of a core's tokio runtime: a started core runs two worker
//! threads, named [`wolf_core::RUNTIME_THREAD_NAME`], however many CPU cores the host has.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`).
//!
//! ## Why this lives in its own binary
//!
//! The test counts every thread of the process that carries the runtime's name. libtest runs a
//! binary's tests on parallel threads of one process, so a neighbour's core would add its own.
//!
//! ## Premises about the components
//!
//! - tokio starts each worker through its blocking pool, and every pool thread takes the
//!   builder's `thread_name`, so the workers and the blocking threads share the name. Right after
//!   `start` no blocking task has run: core runs the file walks, the rescans and `rg` on
//!   `spawn_blocking`, and `start` triggers none of them. So the named threads are the workers
//!   alone; a count above two with the runtime built for two names a blocking thread.
//! - A thread's name is set by the thread itself as it starts. `start` returns after Neovim's
//!   first flush, long after the runtime was built, so every worker has named itself by then.
//! - Linux lists each thread's name in `/proc/self/task/<tid>/comm`, cut to 15 bytes, which the
//!   runtime's name fits. macOS gives a process its own threads' handles through
//!   `proc_pidinfo(PROC_PIDLISTTHREADS)`, and each one's `pth_name` through
//!   `PROC_PIDTHREADINFO`. The test checks its lister against a thread it names itself before it
//!   trusts a count.

mod common;

use std::sync::mpsc;

use wolf_core::RUNTIME_THREAD_NAME;

/// The worker count the task asks a core's runtime for, kept here rather than read from core so
/// that a change to core's own count is caught.
const EXPECTED_WORKERS: usize = 2;

/// The name of the thread the test starts to check that the lister reads this process's names.
const LISTER_CHECK_NAME: &str = "wolf-list-check";

/// The name of every thread of this process, read from `/proc/self/task`.
#[cfg(target_os = "linux")]
fn thread_names() -> Vec<String> {
    std::fs::read_dir("/proc/self/task")
        .expect("failed to list /proc/self/task")
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path().join("comm")).ok())
        .map(|comm| comm.trim_end_matches('\n').to_owned())
        .collect()
}

/// The name of every thread of this process, read through `proc_pidinfo`.
#[cfg(target_os = "macos")]
fn thread_names() -> Vec<String> {
    use std::ffi::{c_int, CStr};

    /// `sys/proc_info.h`'s flavor that lists a process's thread handles, which the pinned
    /// `libc` lacks.
    const PROC_PIDLISTTHREADS: c_int = 6;
    /// Room for more threads than a test process runs.
    const HANDLES_MAX: usize = 4096;

    let pid = std::process::id()
        .try_into()
        .expect("the process id fits a c_int");
    let mut handles = vec![0u64; HANDLES_MAX];
    let capacity = c_int::try_from(std::mem::size_of_val(handles.as_slice()))
        .expect("the handle buffer's size fits a c_int");
    // SAFETY: `handles` is valid for `capacity` bytes, which the call writes at most.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            PROC_PIDLISTTHREADS,
            0,
            handles.as_mut_ptr().cast(),
            capacity,
        )
    };
    let written = usize::try_from(written).unwrap_or(0);
    assert!(
        written > 0,
        "proc_pidinfo(PROC_PIDLISTTHREADS) listed no thread of this process: {}",
        std::io::Error::last_os_error()
    );
    handles.truncate(written / std::mem::size_of::<u64>());

    let info_size = c_int::try_from(std::mem::size_of::<libc::proc_threadinfo>())
        .expect("proc_threadinfo's size fits a c_int");
    handles
        .iter()
        .filter_map(|&handle| {
            // SAFETY: `proc_threadinfo` is plain data, for which all zero bytes are valid.
            let mut info: libc::proc_threadinfo = unsafe { std::mem::zeroed() };
            // SAFETY: `info` is valid for `info_size` bytes, which the call writes at most.
            let got = unsafe {
                libc::proc_pidinfo(
                    pid,
                    libc::PROC_PIDTHREADINFO,
                    handle,
                    std::ptr::addr_of_mut!(info).cast(),
                    info_size,
                )
            };
            // A thread that ended since the listing is skipped.
            if got != info_size {
                return None;
            }
            // SAFETY: `pth_name` is NUL-terminated within its bounds: the kernel cuts a name to
            // leave room for the NUL, and the zeroed buffer ends in zeros.
            let name = unsafe { CStr::from_ptr(info.pth_name.as_ptr()) };
            Some(name.to_string_lossy().into_owned())
        })
        .collect()
}

/// The names [`thread_names`] reads while a thread named [`LISTER_CHECK_NAME`] runs, after
/// asserting the lister finds that thread.
fn checked_thread_names() -> Vec<String> {
    let (named_tx, named_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let check = std::thread::Builder::new()
        .name(LISTER_CHECK_NAME.to_owned())
        .spawn(move || {
            named_tx.send(()).expect("the test stopped listening");
            let _ = done_rx.recv();
        })
        .expect("failed to spawn the lister check thread");
    named_rx
        .recv()
        .expect("the lister check thread ended before it started");

    let names = thread_names();

    drop(done_tx);
    check.join().expect("the lister check thread panicked");
    assert!(
        names.iter().any(|name| name == LISTER_CHECK_NAME),
        "the thread lister must find the running thread named {LISTER_CHECK_NAME:?}; it read \
         {names:?}, so it does not read this process's thread names and no count from it means \
         anything"
    );
    names
}

/// A started core runs exactly [`EXPECTED_WORKERS`] threads named [`RUNTIME_THREAD_NAME`].
#[test]
fn a_started_core_runs_two_runtime_workers() {
    let (core, _waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    let names = checked_thread_names();
    let workers = names
        .iter()
        .filter(|name| name.as_str() == RUNTIME_THREAD_NAME)
        .count();

    core.shutdown().expect("shutdown should be Ok");

    assert_eq!(
        workers, EXPECTED_WORKERS,
        "a started core must run {EXPECTED_WORKERS} threads named {RUNTIME_THREAD_NAME:?}. None \
         means the runtime's threads are not given that name; more means the runtime has more \
         workers, one per CPU core when it keeps tokio's default, or that a blocking-pool thread \
         ran during start; fewer means it has fewer workers. Threads found: {names:?}"
    );
}

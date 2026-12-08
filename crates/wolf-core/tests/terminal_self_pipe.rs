//! Integration test of a terminal session's self-pipe, which its reader polls beside the pty
//! master: opening a session adds a pipe whose read end and write end are both close-on-exec and
//! non-blocking, as `pipe`'s doc comment in `crates/wolf-core/src/terminal/pty.rs` says. A real
//! `/bin/sh` runs in a real pty beside a real, hermetic Neovim.
//!
//! ## Why this lives in its own binary
//!
//! The test finds the session's pipe as the pipe ends that opening it adds to the process.
//! libtest runs a binary's tests on parallel threads of one process, so a neighbour's core,
//! Neovim or session would add pipe ends of its own.
//!
//! ## What it cannot tell
//!
//! The flags are read after `open_terminal` returns, so the test cannot tell a pipe opened with
//! them from one flagged by a later `fcntl`, which leaves a window in which a fork on another
//! thread inherits it.
//!
//! ## Premises about the components
//!
//! - `fstat` reports each end of a pipe as `S_IFIFO`, and `F_GETFL`'s access mode is `O_RDONLY`
//!   for the read end and `O_WRONLY` for the write end. Measured on macOS 27 and on the Linux
//!   worker. The test asserts that opening a session adds both ends, so a listing that misses
//!   the self-pipe fails rather than passing over no descriptor.

mod common;

use std::collections::BTreeMap;

use common::{fresh_cwd, open_session, sh_script, start_core_at};
use wolf_core::TerminalTarget;

/// Where a process lists its own open descriptors, one entry per descriptor number.
#[cfg(target_os = "linux")]
const FD_DIR: &str = "/proc/self/fd";

/// Where a process lists its own open descriptors, one entry per descriptor number.
#[cfg(target_os = "macos")]
const FD_DIR: &str = "/dev/fd";

/// The flags of one pipe end this process holds.
#[derive(Debug)]
struct PipeEnd {
    /// `F_GETFL`'s access mode: `O_RDONLY` for a read end, `O_WRONLY` for a write end.
    access: libc::c_int,
    /// Whether `F_GETFD` has `FD_CLOEXEC`.
    close_on_exec: bool,
    /// Whether `F_GETFL` has `O_NONBLOCK`.
    non_blocking: bool,
}

/// Every pipe end this process holds open, by descriptor number.
fn pipe_ends() -> BTreeMap<i32, PipeEnd> {
    std::fs::read_dir(FD_DIR)
        .unwrap_or_else(|e| panic!("failed to list {FD_DIR}: {e}"))
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter_map(|fd| Some((fd, pipe_end(fd)?)))
        .collect()
}

/// The flags of `fd`, or `None` when it is no pipe or closed, as the listing's own is.
fn pipe_end(fd: i32) -> Option<PipeEnd> {
    // SAFETY: an all-zero `stat` is valid for fstat to fill, and fstat and fcntl's F_GETFD and
    // F_GETFL only read a descriptor number, failing on a closed one.
    let (stat, fd_flags, fl_flags) = unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        if libc::fstat(fd, &mut stat) == -1 {
            return None;
        }
        (
            stat,
            libc::fcntl(fd, libc::F_GETFD),
            libc::fcntl(fd, libc::F_GETFL),
        )
    };
    if stat.st_mode & libc::S_IFMT != libc::S_IFIFO || fd_flags == -1 || fl_flags == -1 {
        return None;
    }
    Some(PipeEnd {
        access: fl_flags & libc::O_ACCMODE,
        close_on_exec: fd_flags & libc::FD_CLOEXEC != 0,
        non_blocking: fl_flags & libc::O_NONBLOCK != 0,
    })
}

/// Opening a session adds a read end and a write end, its self-pipe's, and every pipe end it
/// adds is close-on-exec and non-blocking.
#[test]
fn a_sessions_self_pipe_is_close_on_exec_and_non_blocking() {
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, _waiter) = start_core_at(cwd);

    let before = pipe_ends();
    open_session(&core, TerminalTarget::Window(0), sh_script("exec cat"));
    let added: BTreeMap<i32, PipeEnd> = pipe_ends()
        .into_iter()
        .filter(|(fd, _)| !before.contains_key(fd))
        .collect();

    for (access, which) in [(libc::O_RDONLY, "read"), (libc::O_WRONLY, "write")] {
        assert!(
            added.values().any(|end| end.access == access),
            "premise: opening a session must add the {which} end of its self-pipe, but it added \
             {added:?}, so the flags below would be read from no self-pipe"
        );
    }
    for (fd, end) in &added {
        assert!(
            end.close_on_exec,
            "pipe end {fd}, which opening a session added, lacks FD_CLOEXEC, so a child this \
             process starts inherits it: {end:?}"
        );
        assert!(
            end.non_blocking,
            "pipe end {fd}, which opening a session added, lacks O_NONBLOCK: {end:?}"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

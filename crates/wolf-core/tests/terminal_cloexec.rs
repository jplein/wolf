//! Integration test of the descriptors a terminal session leaves to child processes, from
//! `specs/terminal-panes.md#terminal-sessions`: opening a session leaves no descriptor of this
//! process open across exec, and the session's shell inherits exactly the descriptors this
//! process already left open across exec, none of the session's own. A real `/bin/sh` runs in a
//! real pty beside a real, hermetic Neovim, and the shell itself lists what it inherited.
//!
//! ## Why this lives in its own binary
//!
//! The test reads the close-on-exec flag of every descriptor of the process, and the shell lists
//! every descriptor it inherited. libtest runs a binary's tests on parallel threads of one
//! process, so a neighbour's core or session would add its own descriptors to both.
//!
//! ## What it cannot tell
//!
//! The flags are read after `open_terminal` returns, and across the shell's exec, so the test
//! cannot tell a descriptor opened close-on-exec from one flagged by a later `fcntl`. Only the
//! first leaves no window in which a fork on another thread inherits the descriptor, and a fork
//! in that window cannot be reproduced in a test.
//!
//! ## Premises about the components
//!
//! - `/bin/sh`'s `[ -e <dir>/<n> ]`, over [`FD_DIR`], lists exactly the inherited descriptors
//!   that lack `FD_CLOEXEC`. Measured on the Linux worker's bash 5.3 with descriptor 7 inherited,
//!   over both `/proc/self/fd` and `/dev/fd`, and on macOS with 7 and 9 inherited and with none.
//!   A control descriptor made by `dup`, which never sets the flag, proves on every run that the
//!   scan sees an inherited descriptor.
//! - The shell's scan stops below [`FD_SCAN_END`], so the test asserts that every descriptor of
//!   this process is below it.

mod common;

use std::collections::BTreeSet;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use common::{fresh_cwd, open_session, poll_frame, sh_script, start_core_at};
use wolf_core::{TerminalFrame, TerminalTarget};

/// Where a process lists its own open descriptors, one entry per descriptor number.
#[cfg(target_os = "linux")]
const FD_DIR: &str = "/proc/self/fd";

/// Where a process lists its own open descriptors, one entry per descriptor number.
#[cfg(target_os = "macos")]
const FD_DIR: &str = "/dev/fd";

/// The descriptor number the shell's scan stops below.
const FD_SCAN_END: i32 = 1024;

/// What the shell prints before its list.
const LIST_START: &str = "fds:";

/// What the shell prints after its list.
const LIST_END: &str = ":end";

/// The descriptors from 3 up that this process holds open without `FD_CLOEXEC`, so that a child
/// it forks and execs inherits them. Panics on a descriptor at or past [`FD_SCAN_END`], which the
/// shell's scan would miss.
fn open_across_exec() -> BTreeSet<i32> {
    let listed: Vec<i32> = std::fs::read_dir(FD_DIR)
        .unwrap_or_else(|e| panic!("failed to list {FD_DIR}: {e}"))
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    let beyond: Vec<i32> = listed
        .iter()
        .copied()
        .filter(|&fd| fd >= FD_SCAN_END)
        .collect();
    assert!(
        beyond.is_empty(),
        "descriptors {beyond:?} are at or past {FD_SCAN_END}, where the shell's scan stops, so \
         the shell's list could not be compared with this process's"
    );
    listed
        .into_iter()
        .filter(|&fd| fd >= 3)
        .filter(|&fd| {
            // SAFETY: F_GETFD only reads the flags of a descriptor number, and fails on a closed
            // one, such as the listing's own.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            flags != -1 && flags & libc::FD_CLOEXEC == 0
        })
        .collect()
}

/// The frame's rows joined with nothing between them, so that a list wrapped across rows reads
/// as one line.
fn joined_rows(frame: &TerminalFrame) -> String {
    (0..frame.rows).map(|row| frame.row_text(row)).collect()
}

/// The descriptor numbers the shell printed between [`LIST_START`] and [`LIST_END`], or `None`
/// until it has printed both.
fn shell_list(text: &str) -> Option<BTreeSet<i32>> {
    let start = text.find(LIST_START)? + LIST_START.len();
    let len = text[start..].find(LIST_END)?;
    let list: String = text[start..start + len]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    Some(
        list.split(',')
            .filter(|number| !number.is_empty())
            .map(|number| {
                number.parse().unwrap_or_else(|e| {
                    panic!("the shell's list {list:?} holds {number:?}, no descriptor: {e}")
                })
            })
            .collect(),
    )
}

/// Opening a session leaves every descriptor of this process as it was across exec, and the
/// session's shell inherits only what this process left open across exec before it.
///
/// A descriptor the shell lists beyond `before` was open across exec when the shell was
/// spawned, though `after` may no longer hold it. The control missing from the shell's list
/// means the shell's scan does not see an inherited descriptor, and the comparison proves
/// nothing.
#[test]
fn no_session_descriptor_reaches_a_child() {
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd);

    let file = std::fs::File::open("/dev/null").expect("failed to open /dev/null");
    // SAFETY: dup takes an open descriptor and returns a new one, or -1.
    let control = unsafe { libc::dup(file.as_raw_fd()) };
    assert_ne!(
        control,
        -1,
        "dup failed: {}",
        std::io::Error::last_os_error()
    );
    // SAFETY: dup succeeded, so this test owns the descriptor.
    let control = unsafe { OwnedFd::from_raw_fd(control) };
    let control_fd = control.as_raw_fd();

    let before = open_across_exec();
    assert!(
        before.contains(&control_fd),
        "premise: the control descriptor {control_fd}, made by dup, must be open across exec; \
         this process's list {before:?} lacks it, so the reader does not see such a descriptor"
    );

    let script = format!(
        "l=; n=3; while [ $n -lt {FD_SCAN_END} ]; do [ -e {FD_DIR}/$n ] && l=\"$l,$n\"; \
         n=$((n+1)); done; printf '{LIST_START}%s{LIST_END}\\n' \"$l\"; exec cat"
    );
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(&script));

    let after = open_across_exec();
    let gained: Vec<&i32> = after.difference(&before).collect();
    let lost: Vec<&i32> = before.difference(&after).collect();
    assert_eq!(
        after, before,
        "opening a session changed which descriptors of this process are open across exec: it \
         gained {gained:?} and lost {lost:?}. A gained descriptor reaches every child this \
         process starts from now on."
    );

    let frame = poll_frame(
        &core,
        &waiter,
        id,
        &format!("the shell to print its list up to {LIST_END:?}"),
        |frame| shell_list(&joined_rows(frame)).is_some(),
    );
    let inherited = shell_list(&joined_rows(&frame))
        .expect("poll_frame returned only once the shell printed its list");
    let leaked: Vec<&i32> = inherited.difference(&before).collect();
    let missing: Vec<&i32> = before.difference(&inherited).collect();
    assert_eq!(
        inherited, before,
        "the shell inherited {inherited:?}, against {before:?} this process held open across \
         exec before the session, with the control {control_fd} among them: {leaked:?} more and \
         {missing:?} fewer."
    );

    drop(control);
    core.shutdown().expect("shutdown should be Ok");
}

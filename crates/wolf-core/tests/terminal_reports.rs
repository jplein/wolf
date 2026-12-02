//! Integration tests of what a terminal session does with a program's reports and queries, from
//! `specs/terminal-panes.md`: the replies queued for the pty stop at `TERMINAL_REPLY_QUEUE_MAX`
//! and the cap's budget comes back once they are written; a Kitty graphics query gets no reply;
//! and an `OSC 7` report counts only from an empty, `localhost` or this machine's host, with
//! `terminal_cwd` taking a reported directory only once it is found to exist. A real `/bin/sh`
//! runs in a real pty beside a real, hermetic Neovim.
//!
//! ## Premises about the components
//!
//! - libghostty-vt answers `CSI c` with [`DA1_REPLY`], and writes replies in the order of their
//!   queries. A probe of the pinned library measured both.
//! - A pty holds a bounded amount of input for a program that does not read it, at most
//!   [`PTY_INPUT_SLACK`] on both platforms, after which the writer blocks.
//! - After `stty min 0 time N`, `cat` on a tty reads end of file once N tenths of a second pass
//!   with no input, so `cat | wc -c` counts what the pty held and what arrives while it reads.
//! - Once a frame shows text a program printed, the reader has fed every byte before it, so
//!   every query before it has been answered or dropped and every report before it absorbed.
//! - `uname -n` prints the name `gethostname` returns, on both platforms.
//! - `printf '\033]7;file://%s%s\007' host /abs/dir` emits an `OSC 7` for `/abs/dir` on `host`.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{
    cat_output, frame_text, fresh_cwd, open_session, poll_frame, sh_script, start_core_at,
    wait_for_text, FlushWaiter, CAT_READY, POLL_INTERVAL,
};
use wolf_core::{TerminalFrame, TerminalId, TerminalTarget, WolfCore, TERMINAL_REPLY_QUEUE_MAX};

/// libghostty-vt's reply to a primary device attributes query, `CSI c`.
const DA1_REPLY: &[u8] = b"\x1b[?62;22c";

/// The most input a pty holds for a program that does not read it, with room to spare. A probe
/// writing to a non-blocking master with nothing reading measured 16,432 bytes on Linux and
/// 1,022 on macOS, with the slave in raw mode.
const PTY_INPUT_SLACK: usize = 64 * 1024;

/// How many `CSI c` queries the flood sends: their replies far exceed the cap and the slack.
const FLOOD_QUERIES: usize = 100_000;

/// How long the flood case waits for each of its lines: the shell's idle reads take six
/// seconds on their own, after the flood itself.
const FLOOD_WAIT: Duration = Duration::from_secs(60);

/// The marker each case's shell prints after its last report.
const DONE: &str = "|done";

/// The host the foreign `OSC 7` report names, which no machine has: `.invalid` is reserved.
const FOREIGN_HOST: &str = "wolf-foreign-host.invalid";

/// Starts a core in a fresh canonical cwd, returning it with its waiter and the cwd.
fn start_core() -> (WolfCore, FlushWaiter, PathBuf) {
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd.clone());
    (core, waiter, cwd)
}

/// `path` as UTF-8, failing on a temp path that is not.
fn path_text(path: &Path) -> &str {
    path.to_str()
        .unwrap_or_else(|| panic!("the temp path {} is not UTF-8", path.display()))
}

/// Polls the session's frame until it shows `needle`, for up to [`FLOOD_WAIT`].
fn wait_long_for_text(
    core: &WolfCore,
    waiter: &FlushWaiter,
    id: TerminalId,
    needle: &str,
) -> Arc<TerminalFrame> {
    let deadline = Instant::now() + FLOOD_WAIT;
    loop {
        let frame = core.terminal_frame(id).unwrap_or_else(|| {
            panic!("session {id:?} left the registry while waiting for {needle:?}")
        });
        if frame_text(&frame).contains(needle) {
            return frame;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {FLOOD_WAIT:?} waiting for {needle:?}; the session (exited {:?}) \
             reads:\n{}",
            frame.exited,
            frame_text(&frame)
        );
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The number the shell printed after `key=` in `text`.
fn printed_count(text: &str, key: &str) -> usize {
    let label = format!("{key}=");
    let start = text
        .find(&label)
        .unwrap_or_else(|| panic!("the shell printed no {label}; the frame reads:\n{text}"))
        + label.len();
    let digits: String = text[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("the shell's {label} is not a number; the frame reads:\n{text}"))
}

#[test]
fn a_query_flood_leaves_the_reply_queue_at_its_limit() {
    let (core, waiter, cwd) = start_core();
    let go = cwd.join("go");
    let script = format!(
        "stty raw -echo\n\
         yes \"$(printf '\\033[c')\" | head -n {FLOOD_QUERIES}\n\
         printf 'flooded\\r\\n'\n\
         while [ ! -e '{go}' ]; do sleep 0.1; done\n\
         stty min 0 time 10\n\
         flood=$(cat | wc -c)\n\
         printf '\\033[c'\n\
         stty min 0 time 50\n\
         after=$(cat | wc -c)\n\
         printf 'flood=%s after=%s|done\\r\\n' $flood $after\n\
         exec sleep 1000\n",
        go = path_text(&go)
    );
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(&script));

    wait_long_for_text(&core, &waiter, id, "flooded");
    std::fs::write(&go, b"").expect("failed to create the go file");
    let frame = wait_long_for_text(&core, &waiter, id, DONE);
    let text = frame_text(&frame);
    let flood = printed_count(&text, "flood");
    let after = printed_count(&text, "after");

    assert!(
        flood <= TERMINAL_REPLY_QUEUE_MAX + PTY_INPUT_SLACK,
        "the flood's {} bytes of replies must be cut to the queue's {TERMINAL_REPLY_QUEUE_MAX} \
         bytes plus what the pty held, at most {PTY_INPUT_SLACK}, but the program read {flood}. \
         More means the reply queue is not bounded, or bounded far above its limit.",
        FLOOD_QUERIES * DA1_REPLY.len()
    );
    assert!(
        flood > TERMINAL_REPLY_QUEUE_MAX - DA1_REPLY.len(),
        "the program read {flood} bytes of replies, so the queue never filled to its \
         {TERMINAL_REPLY_QUEUE_MAX} bytes: it drops replies below its limit."
    );
    // After the flood, a full queue has less room than one DA1 reply, so the second CSI c is
    // dropped when written replies are never freed; a shorter reply could still fit.
    assert_eq!(
        after,
        DA1_REPLY.len(),
        "once the flood's replies were read, a CSI c must be answered with its {} bytes, not \
         {after}. 0 means written replies still count against the limit, so the queue stays full \
         and drops every later reply.",
        DA1_REPLY.len()
    );

    core.shutdown().expect("shutdown should be Ok");
}

#[test]
fn a_kitty_graphics_query_is_answered_as_unsupported() {
    let (core, waiter, _cwd) = start_core();
    let script = format!(
        "stty raw -echo; printf '{CAT_READY}\\r\\n'; \
         printf '\\033_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\\033\\\\\\033[c'; exec cat -v"
    );
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(&script));

    let frame = poll_frame(
        &core,
        &waiter,
        id,
        "cat -v to show the device attributes reply",
        |frame| cat_output(frame).contains("^[[?62;22c"),
    );
    let shown = cat_output(&frame);
    assert_eq!(
        shown, "^[[?62;22c",
        "a Kitty graphics query then CSI c must get the device attributes reply alone, which a \
         program reads as no graphics support. ^[_Gi=31;OK^[\\ before it means Kitty graphics are \
         on, so a program is told images work; anything else is a reply nothing asked for."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// What a session that reported `reported` with `OSC 7` from `host`, a shell word, shows: its
/// process cwd, `terminal_cwd` once its marker is on screen, and that frame's `pwd`.
fn report_from(
    core: &WolfCore,
    waiter: &FlushWaiter,
    cwd: &Path,
    host: &str,
    reported: &Path,
) -> (PathBuf, Option<PathBuf>, Option<PathBuf>) {
    let shell_here = cwd.join("shell-here");
    std::fs::create_dir(&shell_here).expect("failed to create shell-here");
    let script = format!(
        "cd '{}' && printf '\\033]7;file://%s%s\\007' {host} '{}' && printf 'reported|done\\n'; \
         exec sleep 1000",
        path_text(&shell_here),
        path_text(reported)
    );
    let id = open_session(core, TerminalTarget::Window(0), sh_script(&script));
    let frame = wait_for_text(core, waiter, id, &format!("reported{DONE}"));
    let terminal_cwd = core.terminal_cwd(id);
    (shell_here, terminal_cwd, frame.pwd.clone())
}

#[test]
fn an_osc7_report_from_another_host_is_ignored() {
    let (core, waiter, cwd) = start_core();
    let reported = cwd.join("osc-foreign");
    std::fs::create_dir(&reported).expect("failed to create osc-foreign");

    let (shell_here, terminal_cwd, pwd) = report_from(
        &core,
        &waiter,
        &cwd,
        &format!("'{FOREIGN_HOST}'"),
        &reported,
    );

    assert_eq!(
        terminal_cwd,
        Some(shell_here),
        "a report of osc-foreign from {FOREIGN_HOST} must not count, so terminal_cwd is the \
         shell's process cwd. osc-foreign means a remote shell's path was taken as local."
    );
    assert_eq!(
        pwd, None,
        "a report from {FOREIGN_HOST} must leave the frame's pwd unset, as no report had come. A \
         path means the report's host was dropped and the report kept."
    );

    core.shutdown().expect("shutdown should be Ok");
}

#[test]
fn an_osc7_report_from_this_host_names_the_cwd() {
    let (core, waiter, cwd) = start_core();
    let reported = cwd.join("osc-local");
    std::fs::create_dir(&reported).expect("failed to create osc-local");

    let (_shell_here, terminal_cwd, _pwd) =
        report_from(&core, &waiter, &cwd, "\"$(uname -n)\"", &reported);

    assert_eq!(
        terminal_cwd,
        Some(reported),
        "a report of osc-local from this machine's own host name must count once the frame after \
         it shows. shell-here means a local host name is taken for a foreign one, or the reader \
         had not checked the reported directory before it built that frame."
    );

    core.shutdown().expect("shutdown should be Ok");
}

#[test]
fn a_reported_directory_that_does_not_exist_falls_back_to_the_process_cwd() {
    let (core, waiter, cwd) = start_core();
    let reported = cwd.join("osc-missing");

    let (shell_here, terminal_cwd, pwd) = report_from(&core, &waiter, &cwd, "''", &reported);

    assert_eq!(
        pwd,
        Some(reported.clone()),
        "premise: a report with an empty host counts, so the frame's pwd must be osc-missing, not \
         {pwd:?}; otherwise the fallback below is not reached through the existence check."
    );
    assert_eq!(
        terminal_cwd,
        Some(shell_here),
        "osc-missing does not exist, so terminal_cwd must fall back to the shell's process cwd. \
         osc-missing means the reported directory is returned without checking that it exists."
    );

    core.shutdown().expect("shutdown should be Ok");
}

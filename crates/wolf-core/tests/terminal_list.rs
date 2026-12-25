//! Integration tests of `wolf-core`'s terminal list: each live terminal's id, program,
//! directory, whether a program other than its shell runs in it, and the window, if any, that
//! shows it, the drawer's included. A real `/bin/sh` runs in a real pty beside a real, hermetic
//! Neovim that holds the windows.
//!
//! ## Premises about the components
//!
//! Each is measured against the real components by the plan's probes and re-observed here by
//! the assertions that rest on it:
//!
//! - `/bin/sh` with no argument on a tty is interactive and echoes what it is typed, so a test
//!   looks for the output of an expression the typed text does not contain.
//! - At an interactive shell's prompt its pty's foreground process group is the shell's own;
//!   while a job runs from it, the job's group; and after `^C` ends the job, the shell's again.
//! - A `^C` typed as soon as the foreground group is the job's can be lost, and the job runs on,
//!   on macOS's bash 3.2 and the Linux worker's bash 5.3 alike: the shell's child takes the
//!   foreground before the job runs. Once the job prints from its own code, a `^C` ends it.
//! - The operating system's view of a shell's cwd is canonical, so it compares equal to a
//!   canonicalized temp path behind macOS's `/var` → `/private/var` link.

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{
    active_window, ex_command, interactive_sh, open_session, poll_until, run_line, settle_for,
    start_core_at, term_ctrl, wait_for_text, win_terminal, FlushWaiter,
};
use wolf_core::{Key, SplitOrientation, TerminalId, TerminalTarget, WolfCore};

/// A vertical split of Neovim's current window.
const SPLIT_CURRENT: TerminalTarget = TerminalTarget::Split {
    win: 0,
    orientation: SplitOrientation::Vertical,
};

/// How long an idle shell is left at its prompt before the list is read.
const PROMPT_SETTLE: Duration = Duration::from_millis(500);

/// One row of the list, as (id, program, directory, running, window, in the drawer).
type Row = (TerminalId, String, Option<PathBuf>, bool, Option<i64>, bool);

/// The terminal list, row by row.
fn rows(core: &WolfCore) -> Vec<Row> {
    core.terminal_list()
        .into_iter()
        .map(|info| {
            (
                info.id,
                info.program,
                info.cwd,
                info.running,
                info.win,
                info.in_drawer,
            )
        })
        .collect()
}

/// Whether the list reports a program running in terminal `id`; `None` when it lists no `id`.
fn running(core: &WolfCore, id: TerminalId) -> Option<bool> {
    core.terminal_list()
        .into_iter()
        .find(|info| info.id == id)
        .map(|info| info.running)
}

/// A fresh, empty directory outside the core's cwd, with its canonical path.
fn other_dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create the other directory");
    let canon = dir
        .path()
        .canonicalize()
        .expect("the other directory should canonicalize");
    (dir, canon)
}

/// Polls until the current window shows terminal `id`, and returns that window.
fn current_window_of(core: &WolfCore, waiter: &FlushWaiter, id: TerminalId) -> i64 {
    poll_until(
        waiter,
        "the terminal's window to be current",
        || {
            let active = core.read_snapshot().active_win;
            active.filter(|win| win_terminal(core, *win) == Some(id))
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the terminal's window was current")
}

/// The list holds every live terminal, ascending, with its program, its shell's directory,
/// no program running at a prompt, and the window that shows it: a pane's, none for a hidden
/// terminal, and the drawer's, flagged as the drawer. A killed terminal leaves it.
#[test]
fn the_terminal_list_reports_each_live_terminal() {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (_dir, other) = other_dir();
    assert_ne!(
        other, cwd,
        "precondition: the other directory must not be the core's cwd"
    );
    let (core, waiter) = start_core_at(cwd.clone());
    let w1 = active_window(&core, &waiter);
    let shown = open_session(&core, TerminalTarget::Window(0), interactive_sh());

    let hidden = open_session(&core, SPLIT_CURRENT, interactive_sh());
    current_window_of(&core, &waiter, hidden);
    run_line(&core, hidden, &format!("cd '{}'", other.display()));
    poll_until(
        &waiter,
        "the hidden-to-be terminal's shell to be in the other directory",
        || core.terminal_cwd(hidden),
        |dir| dir.as_deref() == Some(other.as_path()),
    );
    ex_command(&core, "close");
    poll_until(
        &waiter,
        "`:close` to hide the terminal, so no window shows it",
        || {
            core.read_snapshot()
                .win_buffers
                .values()
                .any(|buffer| buffer.terminal == Some(hidden))
        },
        |any| !*any,
    );

    assert!(
        core.toggle_terminal(),
        "toggle_terminal must start the drawer's terminal"
    );
    let (drawer_win, drawer) = poll_until(
        &waiter,
        "the drawer to open on a terminal",
        || {
            core.read_snapshot()
                .win_buffers
                .iter()
                .find(|(_, buffer)| buffer.is_drawer)
                .and_then(|(win, buffer)| buffer.terminal.map(|id| (*win, id)))
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the drawer showed a terminal");
    settle_for(&waiter, PROMPT_SETTLE);

    let sh = "sh".to_owned();
    let want = vec![
        (shown, sh.clone(), Some(cwd.clone()), false, Some(w1), false),
        (hidden, sh.clone(), Some(other.clone()), false, None, false),
        (drawer, sh, Some(cwd), false, Some(drawer_win), true),
    ];
    let listed = poll_until(
        &waiter,
        "the list to report every live terminal",
        || rows(&core),
        |listed| listed.len() == want.len(),
    );
    assert_eq!(
        listed, want,
        "terminal_list() must read, ascending, as (id, program, cwd, running, window, in the \
         drawer): the pane's {shown:?} in W1 {w1}, the hidden {hidden:?} in the other directory \
         and no window, and the drawer's {drawer:?} in window {drawer_win}, flagged."
    );

    core.close_terminal(shown);
    poll_until(
        &waiter,
        "the killed terminal to leave the list",
        || rows(&core).into_iter().map(|row| row.0).collect::<Vec<_>>(),
        |ids| !ids.contains(&shown),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The list reports a program running in a terminal while its shell runs a foreground job, and
/// none at the prompt before the job or after `^C` ends it.
#[test]
fn the_running_program_query_follows_the_foreground_job() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd);
    let id = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    run_line(&core, id, "echo idle-$((3+3))");
    wait_for_text(&core, &waiter, id, "idle-6");
    settle_for(&waiter, PROMPT_SETTLE);
    assert_eq!(
        running(&core, id),
        Some(false),
        "at the shell's prompt the list must report no program running in {id:?}; true means \
         the shell itself counts as a program."
    );

    run_line(&core, id, "sh -c 'echo job-$((6*7)); exec sleep 1000'");
    wait_for_text(&core, &waiter, id, "job-42");
    poll_until(
        &waiter,
        "the list to report a program running while the job holds the foreground",
        || running(&core, id),
        |running| *running == Some(true),
    );

    core.terminal_key(id, term_ctrl(Key::Char('c')));
    poll_until(
        &waiter,
        "the list to report no program running once ^C ended the job and the shell is back at its \
         prompt",
        || running(&core, id),
        |running| *running == Some(false),
    );

    core.shutdown().expect("shutdown should be Ok");
}

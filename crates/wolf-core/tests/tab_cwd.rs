//! Integration tests of the tab's cwd in `wolf-core`: a terminal started with no directory of
//! its own, the drawer's or a typed `:terminal`'s, starts in the tab's cwd, the tab-local
//! directory `InputEvent::Chdir` sets, and never in a window's `:lcd`. A real shell runs in a
//! real pty beside a real, hermetic Neovim.
//!
//! Each case starts the core in a fresh directory C, sends `Chdir` to a second directory T, then
//! gives the current window a `:lcd` to a third, L. A shell in C means core fell back to its
//! configured cwd; a shell in L means it took the window's directory for the tab's.
//!
//! The drawer runs the user's default shell, so every case pins `SHELL=/bin/sh` first
//! ([`common::pin_default_shell`]).
//!
//! ## Premises about the components
//!
//! - Neovim reports the tab's cwd in a notification of its own, after the `wolf_cwd` that
//!   [`WolfCore::live_cwd`] reads, on the same `DirChanged`. So `live_cwd` reaching L does not
//!   prove the tab's cwd has landed. An `:echo` typed after the `:lcd` redraws after both
//!   notifications, and core applies what Neovim sends in order, so the echo's toast is the
//!   fence.
//! - A typed `:terminal` binds its session in the current window.
//! - Paths are compared with `pwd -P`, since macOS temp dirs sit behind the `/var` →
//!   `/private/var` link.

mod common;

use std::path::PathBuf;

use common::{
    active_window, ex_command, frame_text, poll_frame, poll_until, run_line, start_core_at,
    win_terminal, FlushWaiter,
};
use wolf_core::{InputEvent, TerminalId, WolfCore};

/// The word the fence's `:echo` prints, not a substring of anything else the toast shows.
const FENCE_MARKER: &str = "WOLFTABCWDFENCE";

/// A started core and the three canonical directories its case compares.
struct Fixture {
    core: WolfCore,
    waiter: FlushWaiter,
    /// The core's configured cwd, C.
    start: PathBuf,
    /// The tab's cwd, T, which `Chdir` sets.
    tab: PathBuf,
    /// The current window's `:lcd`, L.
    window: PathBuf,
    _dirs: [tempfile::TempDir; 2],
}

/// A fresh canonical temp directory and the guard that keeps it.
fn canonical_tempdir(what: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("failed to create {what}: {e}"));
    let path = std::fs::canonicalize(dir.path())
        .unwrap_or_else(|e| panic!("failed to canonicalize {what}: {e}"));
    (dir, path)
}

impl Fixture {
    /// Starts a core in C, moves the tab to T with `Chdir`, gives the current window an `:lcd`
    /// to L, and returns once the tab's cwd notification has been applied.
    fn start() -> Self {
        common::pin_default_shell();
        let start = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize C");
        let (tab_dir, tab) = canonical_tempdir("T");
        let (window_dir, window) = canonical_tempdir("L");
        assert!(
            start != tab && tab != window && start != window,
            "C {}, T {} and L {} must be distinct, or a shell's directory cannot say which one \
             core chose",
            start.display(),
            tab.display(),
            window.display()
        );
        let (core, waiter) = start_core_at(start.clone());

        core.send_input(InputEvent::Chdir { path: tab.clone() });
        poll_until(
            &waiter,
            "live_cwd() to follow Chdir into T",
            || core.live_cwd(),
            |cwd| cwd.as_deref() == Some(tab.as_path()),
        );
        ex_command(&core, &format!("lcd {}", window.display()));
        poll_until(
            &waiter,
            "live_cwd() to follow the window's :lcd into L",
            || core.live_cwd(),
            |cwd| cwd.as_deref() == Some(window.as_path()),
        );
        ex_command(&core, &format!("echo '{FENCE_MARKER}'"));
        poll_until(
            &waiter,
            "the fence's :echo to surface in Snapshot.toast",
            || toast_text(&core),
            |text| text.contains(FENCE_MARKER),
        );

        Self {
            core,
            waiter,
            start,
            tab,
            window,
            _dirs: [tab_dir, window_dir],
        }
    }

    /// Asserts session `id`'s shell runs in T. The shell prints `in-6` or `out-8`, which the
    /// typed line does not contain; on a mismatch its `pwd -P` follows.
    fn assert_shell_in_tab_cwd(&self, id: TerminalId, what: &str) {
        run_line(
            &self.core,
            id,
            &format!(
                "if [ \"$(pwd -P)\" = '{}' ]; then echo in-$((2*3)); else echo out-$((2*4)); \
                 pwd -P; fi",
                self.tab.display()
            ),
        );
        let frame = poll_frame(
            &self.core,
            &self.waiter,
            id,
            "the shell to print in-6 or out-8",
            |frame| {
                let text = frame_text(frame);
                text.contains("in-6") || text.contains("out-8")
            },
        );
        assert!(
            frame_text(&frame).contains("in-6"),
            "{what}'s shell must start in the tab's cwd T {}; out-8 means it started elsewhere, \
             and the pwd -P after it names where: C {} is the core's configured cwd, L {} the \
             current window's :lcd. The frame reads:\n{}",
            self.tab.display(),
            self.start.display(),
            self.window.display(),
            frame_text(&frame)
        );
    }

    fn shutdown(self) {
        self.core.shutdown().expect("shutdown should be Ok");
    }
}

/// The current toast's lines, each line's chunk texts joined, lines joined with `\n`.
fn toast_text(core: &WolfCore) -> String {
    let snap = core.read_snapshot();
    snap.toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The session the window flagged `is_drawer` shows, if any.
fn drawer_session(core: &WolfCore) -> Option<TerminalId> {
    core.read_snapshot()
        .win_buffers
        .values()
        .find(|buffer| buffer.is_drawer)
        .and_then(|buffer| buffer.terminal)
}

/// The drawer's shell starts in the tab's cwd, not in the `:lcd` of the window it opens beside.
#[test]
fn the_drawer_starts_in_the_tab_cwd_not_a_window_local_one() {
    let f = Fixture::start();
    f.core.toggle_terminal();
    let id = poll_until(
        &f.waiter,
        "a window flagged is_drawer carrying a session after toggle_terminal",
        || drawer_session(&f.core),
        Option::is_some,
    )
    .expect("poll_until returned only once the drawer window carried a session");
    f.assert_shell_in_tab_cwd(id, "the drawer");
    f.shutdown();
}

/// A typed `:terminal`'s shell starts in the tab's cwd, not in the `:lcd` of the window it
/// binds in.
#[test]
fn a_typed_terminal_starts_in_the_tab_cwd_not_a_window_local_one() {
    let f = Fixture::start();
    let win = active_window(&f.core, &f.waiter);
    ex_command(&f.core, "terminal");
    let id = poll_until(
        &f.waiter,
        "a typed `:terminal` to bind a session in the current window",
        || win_terminal(&f.core, win),
        Option::is_some,
    )
    .expect("poll_until returned only once the window carried a session");
    f.assert_shell_in_tab_cwd(id, "the typed :terminal");
    f.shutdown();
}

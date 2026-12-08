//! Integration tests of showing a terminal in `wolf-core`: one terminal shows in one window, so
//! showing it elsewhere moves it and the window it left falls back to its alternate buffer, or
//! to an empty one; `:buffer` on a placeholder moves it the same way; and the drawer is a slot
//! that shows whichever terminal was put in it. A real `/bin/sh` runs in a real pty beside a
//! real, hermetic Neovim that holds the windows.
//!
//! ## Premises about the components
//!
//! Each is measured against the pinned Neovim by the plan's probes and re-observed here by the
//! assertions that rest on it:
//!
//! - `nvim_win_set_buf` into a window that is not current sets that window's alternate buffer to
//!   the buffer it showed before, as a switch in the current window does.
//! - Once a window's alternate buffer is wiped, `bufnr('#')` in that window is `-1`.
//! - `:buffer <n>` shows an unlisted `nofile` buffer by its number, and fires `BufWinEnter` in
//!   the current window.
//! - `init.lua` routes a typed `:vsplit` to `wolf_do_split`, whose new window becomes current
//!   and shows the buffer the split window showed, and routes no typed `:buffer`.
//! - Paths are compared canonicalized, since macOS temp dirs sit behind the `/var` →
//!   `/private/var` link.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    active_window, ex_command, frame_of, frame_text, interactive_sh, open_session, pid_alive,
    poll_until, probe_values, run_line, settle_for, start_core_at, term_ctrl, term_key,
    terminal_windows, wait_for_pid, wait_for_text, win_terminal, FlushWaiter,
};
use wolf_core::{Key, SplitOrientation, TerminalId, TerminalTarget, WolfCore};

/// A vertical split of Neovim's current window.
const SPLIT_CURRENT: TerminalTarget = TerminalTarget::Split {
    win: 0,
    orientation: SplitOrientation::Vertical,
};

/// How long after a move before a state that must hold is read again.
const MOVE_SETTLE: Duration = Duration::from_millis(500);

/// Makes an interactive shell print `PID=<its pid>`; the quotes keep `PID=` out of the echo.
const PRINT_PID_LINE: &str = "echo PI''D=$$";

/// What one window shows, as (its file, its terminal).
type Shown = (Option<PathBuf>, Option<TerminalId>);

/// Two editor windows side by side on `a.md` and `b.md`, and a terminal shown in the first, as
/// [`two_files_and_a_terminal`] leaves them.
struct TwoFiles {
    core: WolfCore,
    waiter: FlushWaiter,
    cwd: PathBuf,
    /// The window that showed `a.md` before the terminal replaced it.
    w1: i64,
    /// The window on `b.md`, Neovim's current window.
    w2: i64,
    a_md: PathBuf,
    b_md: PathBuf,
    /// `a.md`'s buffer number.
    a_buf: i64,
    /// The terminal shown in [`w1`](Self::w1).
    id: TerminalId,
}

/// Starts a core in a fresh canonical cwd holding `a.md` and `b.md`, `:edit`s `a.md` in the
/// startup window W1, `:vsplit`s it, `:edit`s `b.md` in the new, current window W2, and opens an
/// interactive shell in W1, whose alternate buffer is then `a.md`.
fn two_files_and_a_terminal() -> TwoFiles {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let a_md = cwd.join("a.md");
    let b_md = cwd.join("b.md");
    std::fs::write(&a_md, "# alpha\n").expect("failed to write a.md");
    std::fs::write(&b_md, "# bravo\n").expect("failed to write b.md");
    let (core, waiter) = start_core_at(cwd.clone());
    let w1 = active_window(&core, &waiter);

    ex_command(&core, "edit a.md");
    poll_until(
        &waiter,
        "W1 to show a.md",
        || win_path(&core, w1),
        |path| path.as_deref() == Some(a_md.as_path()),
    );
    ex_command(&core, "vsplit");
    let w2 = poll_until(
        &waiter,
        "`:vsplit` to make a second window current",
        || core.read_snapshot().active_win,
        |active| active.is_some_and(|win| win != w1),
    )
    .expect("poll_until returned only once active_win was another window");
    ex_command(&core, "edit b.md");
    poll_until(
        &waiter,
        "W2 to show b.md",
        || win_path(&core, w2),
        |path| path.as_deref() == Some(b_md.as_path()),
    );
    let a_buf = core
        .read_snapshot()
        .win_buffers
        .get(&w1)
        .map(|buffer| buffer.bufnr)
        .unwrap_or_else(|| panic!("W1 ({w1}) has no win_buffers entry while it shows a.md"));

    let id = open_session(&core, TerminalTarget::Window(w1), interactive_sh());
    assert_eq!(
        (shown(&core, w1), shown(&core, w2)),
        ((None, Some(id)), (Some(b_md.clone()), None)),
        "premise: once open_terminal returns, W1 must show the terminal and W2 b.md, as \
         (file, terminal) per window."
    );
    TwoFiles {
        core,
        waiter,
        cwd,
        w1,
        w2,
        a_md,
        b_md,
        a_buf,
        id,
    }
}

/// The canonical file window `win` shows, if it shows a named buffer.
fn win_path(core: &WolfCore, win: i64) -> Option<PathBuf> {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .and_then(|buffer| buffer.path.clone())
}

/// What window `win` shows, as (its file, its terminal).
fn shown(core: &WolfCore, win: i64) -> Shown {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .map_or((None, None), |buffer| {
            (buffer.path.clone(), buffer.terminal)
        })
}

/// How many windows show terminal `id`.
fn windows_showing(core: &WolfCore, id: TerminalId) -> usize {
    core.read_snapshot()
        .win_buffers
        .values()
        .filter(|buffer| buffer.terminal == Some(id))
        .count()
}

/// What W1 and W2 show, and how many windows show the terminal.
fn view(core: &WolfCore, w1: i64, w2: i64, id: TerminalId) -> (Shown, Shown, usize) {
    (shown(core, w1), shown(core, w2), windows_showing(core, id))
}

/// The window flagged `is_drawer` in `win_buffers`, with the terminal it shows.
fn drawer_window(core: &WolfCore) -> Option<(i64, Option<TerminalId>)> {
    core.read_snapshot()
        .win_buffers
        .iter()
        .find(|(_, buffer)| buffer.is_drawer)
        .map(|(win, buffer)| (*win, buffer.terminal))
}

/// Toggles the drawer and waits for it to show a terminal in the current window, returning the
/// window and the terminal.
fn open_drawer(core: &WolfCore, waiter: &FlushWaiter, desc: &str) -> (i64, TerminalId) {
    assert!(
        core.toggle_terminal(),
        "toggle_terminal must have a terminal to show: {desc}"
    );
    let (win, id, _active) = poll_until(
        waiter,
        desc,
        || {
            let active = core.read_snapshot().active_win;
            drawer_window(core).map(|(win, id)| (win, id, active))
        },
        |drawer| matches!(drawer, Some((win, Some(_), active)) if *active == Some(*win)),
    )
    .expect("poll_until returned only once a drawer window existed");
    (
        win,
        id.expect("poll_until returned only once the drawer showed a terminal"),
    )
}

/// Sends `focus_win(win)` and waits for it to be Neovim's current window.
fn focus(core: &WolfCore, waiter: &FlushWaiter, win: i64) {
    core.focus_win(win);
    poll_until(
        waiter,
        &format!("window {win} to become current after focus_win"),
        || core.read_snapshot().active_win,
        |active| *active == Some(win),
    );
}

/// Whether terminal `id` is in the list, and whether the list reports it in the drawer.
fn listed_in_drawer(core: &WolfCore, id: TerminalId) -> Option<bool> {
    core.terminal_list()
        .into_iter()
        .find(|info| info.id == id)
        .map(|info| info.in_drawer)
}

/// The value `expr` evaluates to in Neovim, read through a probe file in `dir`.
fn probe_one(core: &WolfCore, dir: &Path, expr: &str) -> String {
    probe_values(core, &[expr], &dir.join("show-probe.txt"))
        .pop()
        .expect("probe_values returns one value per expression")
}

/// Showing a terminal that another window shows moves it: the window it left falls back to its
/// alternate buffer, or to a new empty one once that alternate is gone, and one window shows the
/// terminal throughout, whose shell runs on with its output.
#[test]
fn showing_a_terminal_shown_elsewhere_moves_it_and_the_old_window_falls_back() {
    let f = two_files_and_a_terminal();
    let (core, waiter, id, w1, w2) = (&f.core, &f.waiter, f.id, f.w1, f.w2);
    run_line(core, id, "echo moved-$((4+5))");
    wait_for_text(core, waiter, id, "moved-9");
    run_line(core, id, PRINT_PID_LINE);
    let pid = wait_for_pid(core, waiter, id);

    assert!(
        core.bind_terminal(id, TerminalTarget::Window(w2)),
        "bind_terminal of a live terminal into W2 must return true."
    );
    let after_bind = view(core, w1, w2, id);
    assert_eq!(
        after_bind,
        ((Some(f.a_md.clone()), None), (None, Some(id)), 1),
        "right after bind_terminal returns, read with no poll, (W1, W2, windows showing {id:?}) \
         must be ((a.md, None), (None, {id:?}), 1), each window as (file, terminal). W1 still on \
         {id:?} means nothing moved it, or the move landed only later; W1 on no file means it \
         fell back to an empty buffer while its alternate a.md was usable."
    );
    assert!(
        pid_alive(pid),
        "the moved terminal's shell (pid {pid}) must still run: the move must not restart it."
    );
    let frame = frame_of(core, id);
    assert!(
        frame_text(&frame).contains("moved-9"),
        "the moved terminal must keep its screen; the frame reads:\n{}",
        frame_text(&frame)
    );

    focus(core, waiter, w1);
    assert!(
        core.show_terminal(id),
        "show_terminal of a live terminal must return true."
    );
    let want = ((None, Some(id)), (Some(f.b_md.clone()), None), 1);
    poll_until(
        waiter,
        "show_terminal from W1 to move the terminal back to W1 and fall W2 back to its alternate \
         b.md, as (W1, W2, windows showing the terminal)",
        || view(core, w1, w2, id),
        |seen| *seen == want,
    );

    focus(core, waiter, w2);
    ex_command(core, &format!("lua vim.cmd('bwipeout {}')", f.a_buf));
    assert_eq!(
        probe_one(core, &f.cwd, &format!("bufexists({})", f.a_buf)),
        "0",
        "premise: a.md's buffer {} must be wiped, so W1's alternate is gone",
        f.a_buf
    );
    assert!(
        core.show_terminal(id),
        "show_terminal of a live terminal must return true."
    );
    let want = ((None, None), (None, Some(id)), 1);
    poll_until(
        waiter,
        "show_terminal from W2 to move the terminal to W2 and give W1, whose alternate a.md was \
         wiped, an unnamed buffer with no terminal, as (W1, W2, windows showing the terminal); \
         W1 still on the terminal means a window with no usable alternate is left as it is",
        || view(core, w1, w2, id),
        |seen| *seen == want,
    );

    f.core.shutdown().expect("shutdown should be Ok");
}

/// `:buffer` with a placeholder's number shows its terminal in the current window and makes
/// the window that showed it fall back to its alternate buffer.
#[test]
fn buffer_on_a_placeholder_moves_its_terminal_to_the_newest_window() {
    let f = two_files_and_a_terminal();
    let (core, waiter, id, w1, w2) = (&f.core, &f.waiter, f.id, f.w1, f.w2);
    let placeholder = core
        .read_snapshot()
        .win_buffers
        .get(&w1)
        .map(|buffer| buffer.bufnr)
        .unwrap_or_else(|| panic!("W1 ({w1}) has no win_buffers entry while it shows {id:?}"));

    ex_command(core, &format!("buffer {placeholder}"));
    let want = ((Some(f.a_md.clone()), None), (None, Some(id)), 1);
    poll_until(
        waiter,
        "`:buffer` in W2 to show the terminal there and fall W1 back to a.md, as (W1, W2, \
         windows showing the terminal); W1 still on the terminal means nothing guards a \
         placeholder shown without the helpers, and W2 not on it means the guard kept the \
         terminal in the wrong window",
        || view(core, w1, w2, id),
        |seen| *seen == want,
    );
    settle_for(waiter, MOVE_SETTLE);
    assert_eq!(
        view(core, w1, w2, id),
        want,
        "(W1, W2, windows showing {id:?}) must stay ((a.md, None), (None, {id:?}), 1) once the \
         guard has run."
    );

    f.core.shutdown().expect("shutdown should be Ok");
}

/// Showing a terminal while the drawer is the active pane puts it in the drawer, hiding the
/// drawer's own terminal, and the drawer's next opening shows the terminal it last showed.
#[test]
fn showing_a_terminal_with_the_drawer_active_puts_it_in_the_drawer() {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd);
    let pane = open_session(&core, SPLIT_CURRENT, interactive_sh());
    let pane_win = poll_until(
        &waiter,
        "the split terminal's window to be current",
        || {
            let active = core.read_snapshot().active_win;
            active.filter(|win| win_terminal(&core, *win) == Some(pane))
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the terminal's window was current");
    let (drawer, first) = open_drawer(
        &core,
        &waiter,
        "the drawer to open on a terminal of its own, current",
    );
    assert_ne!(
        first, pane,
        "premise: the drawer must start a terminal of its own, not show {pane:?}."
    );

    assert!(
        core.show_terminal(pane),
        "show_terminal of a live terminal must return true."
    );
    let state = || {
        (
            drawer_window(&core),
            win_terminal(&core, pane_win),
            core.live_terminals().contains(&first),
            windows_showing(&core, first),
            core.drawer_terminal(),
            listed_in_drawer(&core, pane),
        )
    };
    let want = (
        Some((drawer, Some(pane))),
        None,
        true,
        0,
        Some(pane),
        Some(true),
    );
    poll_until(
        &waiter,
        "show_terminal with the drawer current to put the terminal in the drawer, as (drawer \
         window and its terminal, the terminal's old window's terminal, the drawer's first \
         terminal live, windows showing it, drawer_terminal(), the list's in_drawer for the \
         shown terminal). The drawer not on it means the show went elsewhere; drawer_terminal() \
         on the first terminal means core does not track what the drawer shows",
        state,
        |seen| *seen == want,
    );

    core.toggle_terminal();
    poll_until(
        &waiter,
        "the toggle from the current drawer to hide it",
        || drawer_window(&core),
        Option::is_none,
    );
    let (_drawer, reopened) = open_drawer(&core, &waiter, "the drawer to open again");
    assert_eq!(
        reopened, pane,
        "the drawer must reopen on {pane:?}, the terminal it last showed, not {reopened:?}."
    );
    let mut live = core.live_terminals();
    live.sort();
    let mut both = vec![pane, first];
    both.sort();
    assert_eq!(
        live, both,
        "the drawer's toggles must start no terminal and end none: live must be {both:?}."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Moving the drawer's terminal to a pane closes the drawer, the next toggle starts another
/// terminal while the moved one stays in its pane, and `:buffer` on the drawer's placeholder
/// from a pane moves that one out and closes the drawer again.
#[test]
fn moving_the_drawers_terminal_to_a_pane_closes_the_drawer() {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd);
    let w1 = active_window(&core, &waiter);
    let (_drawer, x) = open_drawer(&core, &waiter, "the drawer to open on a terminal");

    focus(&core, &waiter, w1);
    assert!(
        core.show_terminal(x),
        "show_terminal of the drawer's live terminal must return true."
    );
    poll_until(
        &waiter,
        "show_terminal from W1 to move the drawer's terminal into W1 and close the drawer, as \
         (drawer window, W1's terminal, the terminal live); a drawer window left means moving \
         its terminal out did not close it",
        || {
            (
                drawer_window(&core),
                win_terminal(&core, w1),
                core.live_terminals().contains(&x),
            )
        },
        |seen| *seen == (None, Some(x), true),
    );

    core.terminal_key(x, term_ctrl(Key::Char('w')));
    core.terminal_key(x, term_key(Key::Char('v')));
    let split = poll_until(
        &waiter,
        "<C-w>v in the moved terminal's pane to split it with a second terminal; none means the \
         router refused a split of a terminal no longer in the drawer",
        || {
            terminal_windows(&core)
                .into_iter()
                .find(|(_, id)| *id != x)
                .map(|(_, id)| id)
        },
        Option::is_some,
    )
    .expect("poll_until returned only once a second terminal was shown");

    assert!(
        core.toggle_terminal(),
        "toggle_terminal must have a terminal to show"
    );
    let (drawer, y, w1_shows) = poll_until(
        &waiter,
        "the toggle to open the drawer on a terminal",
        || {
            let drawer = drawer_window(&core);
            (
                drawer.map(|(win, _)| win),
                drawer.and_then(|(_, id)| id),
                win_terminal(&core, w1),
            )
        },
        |(drawer, id, _)| drawer.is_some() && id.is_some(),
    );
    let (drawer, y) = (
        drawer.expect("polled until Some"),
        y.expect("polled until Some"),
    );
    assert!(
        y != x && y != split && w1_shows == Some(x),
        "the toggle must start a new terminal for the drawer and leave W1 on {x:?}: it shows \
         {y:?} (the moved terminal is {x:?}, the split's {split:?}) and W1 shows {w1_shows:?}. \
         The drawer on {x:?} means the toggle took the drawer's last terminal back from its \
         pane."
    );

    focus(&core, &waiter, w1);
    let placeholder = core
        .read_snapshot()
        .win_buffers
        .get(&drawer)
        .map(|buffer| buffer.bufnr)
        .unwrap_or_else(|| panic!("the drawer window {drawer} has no win_buffers entry"));
    ex_command(&core, &format!("buffer {placeholder}"));
    let want = (None, Some(y), true, 0);
    poll_until(
        &waiter,
        "`:buffer` with the drawer's placeholder in W1 to move its terminal there and close the \
         drawer, as (drawer window, W1's terminal, the replaced terminal live, windows showing \
         it); a drawer window left means nothing guards a placeholder shown without the helpers",
        || {
            (
                drawer_window(&core),
                win_terminal(&core, w1),
                core.live_terminals().contains(&x),
                windows_showing(&core, x),
            )
        },
        |seen| *seen == want,
    );
    settle_for(&waiter, MOVE_SETTLE);
    assert_eq!(
        (
            drawer_window(&core),
            win_terminal(&core, w1),
            core.live_terminals().contains(&x),
            windows_showing(&core, x),
        ),
        want,
        "(drawer window, W1's terminal, {x:?} live, windows showing {x:?}) must stay \
         (None, {y:?}, true, 0) once the guard has run."
    );

    core.shutdown().expect("shutdown should be Ok");
}

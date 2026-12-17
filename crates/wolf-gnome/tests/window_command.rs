//! Table-driven tests for `wolf_gnome::window_command`, the seam that decides what a `wolf`
//! command's `new-`, `close-` or `focus-` acts on, why a new tab of another machine did not open,
//! and what a `close-tab` command answers once Close Tab has run on its tab
//! (`specs/wolf-command.md` §3).
//!
//! Pure: no display and no Neovim. The IDs are random, and the windows are passed out of
//! stacking order, `wb` before the frontmost `wa`, so only `frontmost` can put `new-tab`'s window
//! right. Whether the coordinator feeds the seam its live windows and carries the target out is
//! `smoke_headless/window_commands.rs`'s question.

use std::path::PathBuf;

use wolf_core::{CloseTabAnswer, SessionId, TabId, WindowCommand, WindowId};
use wolf_gnome::window_command::{
    attach, close_tab_reply, remote_not_opened, target, Attach, CloseTabReply, CommandWindow,
    LocalAttach, RemoteAttach, Target,
};

/// A `new-tab` in `window`, with neither `--session` nor `--dir`.
fn new_tab(window: Option<WindowId>) -> WindowCommand {
    WindowCommand::NewTab {
        window,
        session: None,
        dir: None,
        machine: None,
    }
}

/// One case of [`target_picks_what_each_command_acts_on`]: its row label, the command, the live
/// windows, the frontmost one, and the target it must give.
type TargetRow<'a> = (
    &'a str,
    WindowCommand,
    &'a [CommandWindow],
    Option<WindowId>,
    Target,
);

/// GC1: `target` picks the window or tab each command acts on, `new-tab` without a window the
/// frontmost one, or a new window when none is live, and an ID no live window or tab holds is
/// `NotFound`, naming the ID.
#[test]
fn target_picks_what_each_command_acts_on() {
    let (wa, wb, u) = (WindowId::random(), WindowId::random(), WindowId::random());
    let (ta1, ta2, tb1, v) = (
        TabId::random(),
        TabId::random(),
        TabId::random(),
        TabId::random(),
    );
    let windows = [
        CommandWindow {
            id: wb,
            tabs: vec![tb1],
        },
        CommandWindow {
            id: wa,
            tabs: vec![ta1, ta2],
        },
    ];
    let no_window = Target::NotFound(format!("no window has ID {u}"));
    let no_tab = Target::NotFound(format!("no tab has ID {v}"));
    let rows: [TargetRow<'_>; 13] = [
        (
            "1, new-window",
            WindowCommand::NewWindow {
                session: None,
                dir: None,
                machine: None,
            },
            &windows,
            Some(wa),
            Target::NewWindow(Attach::Local(LocalAttach::Empty)),
        ),
        (
            "2, new-tab with no window, which goes to the frontmost wa, passed second",
            new_tab(None),
            &windows,
            Some(wa),
            Target::NewTab(wa, Attach::Local(LocalAttach::Empty)),
        ),
        (
            "3, new-tab with no window and no live window",
            new_tab(None),
            &[],
            None,
            Target::NewWindow(Attach::Local(LocalAttach::Empty)),
        ),
        (
            "4, new-tab naming wb, which is not frontmost",
            new_tab(Some(wb)),
            &windows,
            Some(wa),
            Target::NewTab(wb, Attach::Local(LocalAttach::Empty)),
        ),
        (
            "5, new-tab naming u, which no window has",
            new_tab(Some(u)),
            &windows,
            Some(wa),
            no_window.clone(),
        ),
        (
            "6, close-window naming wb",
            WindowCommand::CloseWindow { window: wb },
            &windows,
            Some(wa),
            Target::CloseWindow(wb),
        ),
        (
            "7, close-window naming u",
            WindowCommand::CloseWindow { window: u },
            &windows,
            Some(wa),
            no_window.clone(),
        ),
        (
            "8, focus-window naming wa",
            WindowCommand::FocusWindow { window: wa },
            &windows,
            Some(wa),
            Target::FocusWindow(wa),
        ),
        (
            "9, focus-window naming u",
            WindowCommand::FocusWindow { window: u },
            &windows,
            Some(wa),
            no_window,
        ),
        (
            "10, close-tab naming ta2, wa's second tab",
            WindowCommand::CloseTab { tab: ta2 },
            &windows,
            Some(wa),
            Target::CloseTab(wa, ta2),
        ),
        (
            "11, close-tab naming v, which no tab has",
            WindowCommand::CloseTab { tab: v },
            &windows,
            Some(wa),
            no_tab,
        ),
        (
            "12, focus-tab naming tb1 under --no-focus-window",
            WindowCommand::FocusTab {
                tab: tb1,
                focus_window: false,
            },
            &windows,
            Some(wa),
            Target::FocusTab {
                window: wb,
                tab: tb1,
                focus_window: false,
            },
        ),
        (
            "13, focus-tab naming ta1",
            WindowCommand::FocusTab {
                tab: ta1,
                focus_window: true,
            },
            &windows,
            Some(wa),
            Target::FocusTab {
                window: wa,
                tab: ta1,
                focus_window: true,
            },
        ),
    ];
    for (row, command, live, frontmost, expected) in rows {
        assert_eq!(
            target(&command, live, frontmost),
            expected,
            "GC1 row {row}: over the windows {live:?} with frontmost {frontmost:?}, where wa is \
             {wa}, wb {wb}, u {u} and v {v}, the command acts on the left value, and must act on \
             the right."
        );
    }
}

/// GC2: `close_tab_reply` answers `Closed` once the tab is gone, waits on a live tab only when its
/// Neovim answered `Closing`, and refuses on any other answer or none.
#[test]
fn close_tab_reply_follows_the_tab_and_its_neovim_answer() {
    let rows: [(bool, Option<CloseTabAnswer>, CloseTabReply); 8] = [
        (false, None, CloseTabReply::Closed),
        (false, Some(CloseTabAnswer::Closing), CloseTabReply::Closed),
        (false, Some(CloseTabAnswer::NoAnswer), CloseTabReply::Closed),
        (true, Some(CloseTabAnswer::Closing), CloseTabReply::Closing),
        (true, Some(CloseTabAnswer::Refused), CloseTabReply::Refused),
        (true, Some(CloseTabAnswer::Waiting), CloseTabReply::Refused),
        (true, Some(CloseTabAnswer::NoAnswer), CloseTabReply::Refused),
        (true, None, CloseTabReply::Refused),
    ];
    for (open, answer, expected) in rows {
        assert_eq!(
            close_tab_reply(open, answer),
            expected,
            "GC2: a close-tab whose tab is open {open} after Close Tab, its Neovim having \
             answered {answer:?}, replies the left value and must reply the right."
        );
    }
}

/// SX19: `attach` reads a `new-` command's `--session` or `--dir`, and `target` carries it into
/// the window or tab it opens.
#[test]
fn new_window_and_new_tab_carry_their_attach() {
    let (wa, s) = (WindowId::random(), SessionId::random());
    let dir = PathBuf::from("/wolf-window-command-test/project");
    let windows = [CommandWindow {
        id: wa,
        tabs: vec![TabId::random()],
    }];
    let rows = [
        (
            "new-window --dir",
            WindowCommand::NewWindow {
                session: None,
                dir: Some(dir.clone()),
                machine: None,
            },
            Attach::Local(LocalAttach::Dir(dir.clone())),
            Target::NewWindow(Attach::Local(LocalAttach::Dir(dir.clone()))),
        ),
        (
            "new-tab --dir",
            WindowCommand::NewTab {
                window: None,
                session: None,
                dir: Some(dir.clone()),
                machine: None,
            },
            Attach::Local(LocalAttach::Dir(dir.clone())),
            Target::NewTab(wa, Attach::Local(LocalAttach::Dir(dir.clone()))),
        ),
        (
            "new-window --session",
            WindowCommand::NewWindow {
                session: Some(s),
                dir: None,
                machine: None,
            },
            Attach::Local(LocalAttach::Session(s)),
            Target::NewWindow(Attach::Local(LocalAttach::Session(s))),
        ),
        (
            "new-tab --window --session",
            WindowCommand::NewTab {
                window: Some(wa),
                session: Some(s),
                dir: None,
                machine: None,
            },
            Attach::Local(LocalAttach::Session(s)),
            Target::NewTab(wa, Attach::Local(LocalAttach::Session(s))),
        ),
    ];
    for (row, command, attached, expected) in rows {
        assert_eq!(
            (attach(&command), target(&command, &windows, Some(wa))),
            (attached, expected),
            "SX19 row {row}: the command's (attach, target) is the left value and must be the \
             right; LocalAttach::Empty means the flag is dropped, so the tab opens empty."
        );
    }
}

/// GW1: `attach` of a `new-` command naming a machine is that machine's session or directory,
/// and one naming no machine stays this machine's.
#[test]
fn attach_names_the_machine_of_a_session_or_dir() {
    let s = SessionId::random();
    let dir = PathBuf::from("/wolf-window-command-test/remote");
    let new_tab = |session: Option<SessionId>, dir: Option<PathBuf>, machine: Option<&str>| {
        WindowCommand::NewTab {
            window: None,
            session,
            dir,
            machine: machine.map(str::to_owned),
        }
    };
    let rows = [
        (
            "new-tab --host m --session",
            new_tab(Some(s), None, Some("m")),
            Attach::Remote(RemoteAttach::Session {
                machine: "m".to_owned(),
                session: s,
            }),
        ),
        (
            "new-tab --host m --dir",
            new_tab(None, Some(dir.clone()), Some("m")),
            Attach::Remote(RemoteAttach::Dir {
                machine: "m".to_owned(),
                dir: dir.clone(),
            }),
        ),
        (
            "new-tab --session",
            new_tab(Some(s), None, None),
            Attach::Local(LocalAttach::Session(s)),
        ),
        (
            "new-tab --dir",
            new_tab(None, Some(dir.clone()), None),
            Attach::Local(LocalAttach::Dir(dir.clone())),
        ),
    ];
    for (row, command, expected) in rows {
        assert_eq!(
            attach(&command),
            expected,
            "GW1 row {row}: the command's attach is the left value and must be the right; \
             Session or Dir for a row naming m means the machine is dropped, so the tab attaches \
             on this machine."
        );
    }
}

/// GW2: the refusal of a `new-` command whose tab of another machine did not open names the
/// session or the directory on that machine, and why.
#[test]
fn a_remote_refusal_names_its_folder_and_why() {
    let s = SessionId::random();
    let dir = PathBuf::from("/wolf-window-command-test/remote");
    let rows = [
        (
            "--host m --session",
            RemoteAttach::Session {
                machine: "m".to_owned(),
                session: s,
            },
            format!("Session not opened for m:{s}: the broker said no"),
        ),
        (
            "--host m --dir",
            RemoteAttach::Dir {
                machine: "m".to_owned(),
                dir,
            },
            "Session not opened for m:/wolf-window-command-test/remote: the broker said no"
                .to_owned(),
        ),
    ];
    for (row, remote, expected) in rows {
        assert_eq!(
            remote_not_opened(&remote, "the broker said no"),
            expected,
            "GW2 row {row}: the refusal is the left value and must be the right; one that ends \
             at the folder dropped the reason, so `wolf` would say nothing of why."
        );
    }
}

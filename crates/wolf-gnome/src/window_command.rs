//! The pure, GTK-free decisions of the `wolf` command's `new-`, `close-` and `focus-` commands
//! (`specs/wolf-command.md` §3): what a drained [`WindowCommand`] acts on ([`target`]), what its
//! new tab attaches ([`attach`]), why a new tab of another machine did not open
//! ([`remote_not_opened`]), and what a `close-tab` command answers once Close Tab has run on its
//! tab ([`close_tab_reply`]). These are its pure seams.
//!
//! The coordinator gathers the live windows, carries the answer out and answers the command;
//! nothing here touches a widget, a Neovim or the store.

use std::path::PathBuf;

use wolf_core::{CloseTabAnswer, SessionId, TabId, WindowCommand, WindowId};

use crate::{session_ui, title};

/// The message of a `new-window` whose window did not open.
pub const NEW_WINDOW_NOT_OPENED: &str = "New window not opened: its Neovim did not start";

/// The message of a `new-tab` whose tab did not open.
pub const NEW_TAB_NOT_OPENED: &str = "New tab not opened: its Neovim did not start";

/// The message of a refused `close-window` or `close-tab`.
pub const CLOSE_REFUSED: &str = "a tab has unsaved changes or its Neovim waits on you";

/// A live window as a command reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandWindow {
    /// The window's ID.
    pub id: WindowId,
    /// Its tabs' IDs.
    pub tabs: Vec<TabId>,
}

/// What the tab of a `new-window` or `new-tab` attaches: of this machine, which the coordinator
/// plans, or of `--host`'s, which that machine's broker finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attach {
    /// What it attaches on this machine.
    Local(LocalAttach),
    /// What it attaches on another machine.
    Remote(RemoteAttach),
}

/// What the tab of a `new-window` or `new-tab` naming no machine attaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalAttach {
    /// Nothing: an empty tab.
    Empty,
    /// The session `--session` names, which the coordinator starts when it is saved.
    Session(SessionId),
    /// The directory `--dir` names, absolute, opened as Open Folder's steps 2 and 3 open it.
    Dir(PathBuf),
}

/// What the tab of a `new-window` or `new-tab` naming `--host`'s machine attaches there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteAttach {
    /// The session `--session` names on `machine`, by the name given to `ssh`.
    Session { machine: String, session: SessionId },
    /// The directory `--dir` names on `machine`, canonical there, opened as Open Remote Folder's
    /// steps 2 and 3 open it.
    Dir { machine: String, dir: PathBuf },
}

impl RemoteAttach {
    /// The machine, by the name given to `ssh`.
    #[must_use]
    pub fn machine(&self) -> &str {
        match self {
            Self::Session { machine, .. } | Self::Dir { machine, .. } => machine,
        }
    }
}

/// The refusal of a `new-window` or `new-tab` whose tab attaching `remote` did not open for
/// `error`: [`session_ui::session_not_opened`] of the session's ID or the directory, located on
/// its machine.
#[must_use]
pub fn remote_not_opened(remote: &RemoteAttach, error: &str) -> String {
    let named = match remote {
        RemoteAttach::Session { machine, session } => {
            title::located(&session.to_string(), Some(machine))
        }
        RemoteAttach::Dir { machine, dir } => title::located(&dir.to_string_lossy(), Some(machine)),
    };
    session_ui::session_not_opened(&named, error)
}

/// What the tab `command` opens attaches: [`LocalAttach::Empty`] for a command that names neither
/// a session nor a directory, and for a command that opens no tab.
#[must_use]
pub fn attach(command: &WindowCommand) -> Attach {
    let machine = command.machine().map(str::to_owned);
    match (command.session(), command.dir(), machine) {
        (Some(session), _, Some(machine)) => {
            Attach::Remote(RemoteAttach::Session { machine, session })
        }
        (None, Some(dir), Some(machine)) => Attach::Remote(RemoteAttach::Dir {
            machine,
            dir: dir.to_path_buf(),
        }),
        (Some(session), _, None) => Attach::Local(LocalAttach::Session(session)),
        (None, Some(dir), None) => Attach::Local(LocalAttach::Dir(dir.to_path_buf())),
        (None, None, _) => Attach::Local(LocalAttach::Empty),
    }
}

/// The refusal of a `new-window` or `new-tab` whose `--session` names `session`, which runs
/// inside the app and so shows in its own tab alone (`specs/wolf-command.md#3-commands`).
#[must_use]
pub fn runs_inside(session: SessionId) -> String {
    format!("session {session} runs inside Wolf, so only the tab it runs in shows it")
}

/// What a drained command acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Open a window with one tab, which attaches this.
    NewWindow(Attach),
    /// Open a tab in this window, which attaches this.
    NewTab(WindowId, Attach),
    /// Close this window.
    CloseWindow(WindowId),
    /// Raise this window.
    FocusWindow(WindowId),
    /// Close this tab of this window.
    CloseTab(WindowId, TabId),
    /// Select this tab of this window, and raise the window when `focus_window` holds.
    FocusTab {
        /// The tab's window.
        window: WindowId,
        /// The tab.
        tab: TabId,
        /// Whether the window is raised too; `false` under `--no-focus-window`.
        focus_window: bool,
    },
    /// An ID names no live window or tab: the command fails `not-found` with this message.
    NotFound(String),
}

/// What `command` acts on, over the live `windows` and the `frontmost` one, the first of the
/// stacking order.
///
/// `new-tab` without a window opens in the frontmost window, and with no live window opens a
/// window, as `new-window` does. An ID no live window or tab holds is [`Target::NotFound`],
/// whose message names it as core's `answer_query` does.
#[must_use]
pub fn target(
    command: &WindowCommand,
    windows: &[CommandWindow],
    frontmost: Option<WindowId>,
) -> Target {
    let live = |id: WindowId| windows.iter().any(|window| window.id == id);
    let holding = |tab: TabId| {
        windows
            .iter()
            .find(|window| window.tabs.contains(&tab))
            .map(|window| window.id)
    };
    let no_window = |id: WindowId| Target::NotFound(format!("no window has ID {id}"));
    let no_tab = |tab: TabId| Target::NotFound(format!("no tab has ID {tab}"));
    match *command {
        WindowCommand::NewWindow { .. } => Target::NewWindow(attach(command)),
        WindowCommand::NewTab { window: None, .. } => match frontmost {
            Some(id) => Target::NewTab(id, attach(command)),
            None => Target::NewWindow(attach(command)),
        },
        WindowCommand::NewTab {
            window: Some(id), ..
        } if live(id) => Target::NewTab(id, attach(command)),
        WindowCommand::CloseWindow { window } if live(window) => Target::CloseWindow(window),
        WindowCommand::FocusWindow { window } if live(window) => Target::FocusWindow(window),
        WindowCommand::NewTab {
            window: Some(id), ..
        }
        | WindowCommand::CloseWindow { window: id }
        | WindowCommand::FocusWindow { window: id } => no_window(id),
        WindowCommand::CloseTab { tab } => {
            holding(tab).map_or_else(|| no_tab(tab), |window| Target::CloseTab(window, tab))
        }
        WindowCommand::FocusTab { tab, focus_window } => holding(tab).map_or_else(
            || no_tab(tab),
            |window| Target::FocusTab {
                window,
                tab,
                focus_window,
            },
        ),
    }
}

/// What a `close-tab` command answers once Close Tab has run on its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseTabReply {
    /// The tab closed: answer `done`.
    Closed,
    /// The tab's Neovim closes it through a drained `close_tab`: answer `done` once it has.
    Closing,
    /// The tab stays open: answer `refused`.
    Refused,
}

/// What a `close-tab` command answers, given whether its tab is still `open` once Close Tab has
/// run, and what the tab's Neovim answered Close Tab's ask, `None` when it was not asked.
///
/// A tab still open closes later only on [`CloseTabAnswer::Closing`]; on any other answer, or
/// none, it stays open, as when its Neovim refused or waits on the user.
#[must_use]
pub fn close_tab_reply(open: bool, answer: Option<CloseTabAnswer>) -> CloseTabReply {
    match (open, answer) {
        (false, _) => CloseTabReply::Closed,
        (true, Some(CloseTabAnswer::Closing)) => CloseTabReply::Closing,
        (true, _) => CloseTabReply::Refused,
    }
}

//! The methods of [`FfiOpenItem`], one drained request: a resolved open request or a window
//! command.

use std::cell::RefCell;

use crate::discriminants::{open_kind, window_command};
use crate::{guarded, FfiOpenItem};
use wolf_core::{
    ErrorCode, OpenRequest, OpenTarget, OpenWait, SessionId, TabId, TakenCommand, WindowCommand,
    WindowId,
};

impl FfiOpenItem {
    /// An activate request, as `""` resolves to.
    pub(crate) fn activate() -> Self {
        Self {
            target: OpenTarget::Activate,
            session_id: None,
            machine: None,
            wait: RefCell::new(None),
            command: None,
            reply: RefCell::new(None),
        }
    }

    pub(crate) fn of(request: &OpenRequest, wait: Option<OpenWait>) -> FfiOpenItem {
        FfiOpenItem {
            target: request.target(),
            session_id: request.session_id,
            machine: request.machine.clone(),
            wait: RefCell::new(wait),
            command: None,
            reply: RefCell::new(None),
        }
    }

    /// The item of a taken window command, which answers it.
    pub(crate) fn of_command(taken: TakenCommand) -> FfiOpenItem {
        FfiOpenItem {
            machine: taken.command.machine().map(str::to_owned),
            command: Some(taken.command.clone()),
            reply: RefCell::new(Some(taken)),
            ..FfiOpenItem::activate()
        }
    }

    /// Whether the item still holds a wait, which
    /// [`WolfCoreHandle::wait_on`](crate::WolfCoreHandle::wait_on) takes.
    #[must_use]
    pub fn waits(&self) -> bool {
        guarded(None, false, || self.wait.borrow().is_some())
    }

    /// The target's `open_kind` discriminant.
    #[must_use]
    pub fn kind(&self) -> u8 {
        guarded(None, open_kind::ACTIVATE, || match self.target {
            OpenTarget::Activate => open_kind::ACTIVATE,
            OpenTarget::Directory(_) => open_kind::DIRECTORY,
            OpenTarget::File(_) => open_kind::FILE,
        })
    }

    /// The resolved path, `""` for an activate request.
    #[must_use]
    pub fn path(&self) -> String {
        guarded(None, String::new(), || match &self.target {
            OpenTarget::Activate => String::new(),
            OpenTarget::Directory(path) | OpenTarget::File(path) => {
                path.to_string_lossy().into_owned()
            }
        })
    }

    /// The request's `WOLF_SESSION_ID` in its lowercase form, `""` when it carried none.
    #[must_use]
    pub fn session_id(&self) -> String {
        guarded(None, String::new(), || {
            self.session_id.map(|id| id.to_string()).unwrap_or_default()
        })
    }

    /// The `window_command` discriminant: `OPEN` for an open request, else the command's.
    #[must_use]
    pub fn command(&self) -> u8 {
        guarded(None, window_command::OPEN, || match &self.command {
            None => window_command::OPEN,
            Some(WindowCommand::NewWindow { .. }) => window_command::NEW_WINDOW,
            Some(WindowCommand::NewTab { .. }) => window_command::NEW_TAB,
            Some(WindowCommand::CloseWindow { .. }) => window_command::CLOSE_WINDOW,
            Some(WindowCommand::CloseTab { .. }) => window_command::CLOSE_TAB,
            Some(WindowCommand::FocusWindow { .. }) => window_command::FOCUS_WINDOW,
            Some(WindowCommand::FocusTab { .. }) => window_command::FOCUS_TAB,
        })
    }

    /// The command's window ID, lowercase; `""` when it names none.
    #[must_use]
    pub fn command_window(&self) -> String {
        guarded(None, String::new(), || match &self.command {
            Some(
                WindowCommand::NewTab {
                    window: Some(id), ..
                }
                | WindowCommand::CloseWindow { window: id }
                | WindowCommand::FocusWindow { window: id },
            ) => id.to_string(),
            _ => String::new(),
        })
    }

    /// The command's tab ID, lowercase; `""` when it names none.
    #[must_use]
    pub fn command_tab(&self) -> String {
        guarded(None, String::new(), || match &self.command {
            Some(WindowCommand::CloseTab { tab } | WindowCommand::FocusTab { tab, .. }) => {
                tab.to_string()
            }
            _ => String::new(),
        })
    }

    /// Whether `focus-tab` focuses its window too; `true` for every other item.
    #[must_use]
    pub fn focus_window(&self) -> bool {
        guarded(None, true, || match &self.command {
            Some(WindowCommand::FocusTab { focus_window, .. }) => *focus_window,
            _ => true,
        })
    }

    /// The session a `new-window` or `new-tab` attaches its tab to, lowercase; `""` when it names
    /// none.
    #[must_use]
    pub fn command_session(&self) -> String {
        guarded(None, String::new(), || {
            self.command
                .as_ref()
                .and_then(WindowCommand::session)
                .map(|id| id.to_string())
                .unwrap_or_default()
        })
    }

    /// The directory, absolute, a `new-window` or `new-tab` opens its tab on; `""` when it names
    /// none.
    #[must_use]
    pub fn command_dir(&self) -> String {
        guarded(None, String::new(), || {
            self.command
                .as_ref()
                .and_then(WindowCommand::dir)
                .map(|dir| dir.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
    }

    /// The machine the request's path, or the command's session or directory, is on, by the name
    /// given to `ssh`; `""` for this machine.
    #[must_use]
    pub fn machine(&self) -> String {
        guarded(None, String::new(), || {
            self.machine.clone().unwrap_or_default()
        })
    }

    /// Answers the command with the window and tab it acted on and the session the tab attached,
    /// each `""` (or an ID that does not parse) for none. A no-op on an open request or an
    /// answered item.
    pub fn answer(&self, window: String, tab: String, session: String) {
        guarded(None, (), || {
            if let Some(taken) = self.reply.borrow_mut().take() {
                taken.done(
                    SessionId::parse(&session),
                    WindowId::parse(&window),
                    TabId::parse(&tab),
                );
            }
        });
    }

    /// Answers the command `refused`, with `message`. A no-op on an open request or an
    /// answered item.
    pub fn answer_refused(&self, message: String) {
        guarded(None, (), || self.fail(ErrorCode::Refused, message));
    }

    /// Answers the command `not-found`, with `message`. A no-op on an open request or an
    /// answered item.
    pub fn answer_not_found(&self, message: String) {
        guarded(None, (), || self.fail(ErrorCode::NotFound, message));
    }

    fn fail(&self, code: ErrorCode, message: String) {
        let taken = self.reply.borrow_mut().take();
        if let Some(taken) = taken {
            taken.fail(code, message);
        }
    }
}

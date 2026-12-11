//! One tab's core: the client of a session server, inside the app or the session's own server
//! process (`specs/application-state.md#8-one-neovim-per-tab`), and the start of one as
//! [`session_ui::core_start`] decides it. [`TabCore`] derefs to [`CoreApi`], so every widget
//! drives either alike.
//!
//! The registry calls that find or start a session, and the attach itself, block the GTK main
//! thread: a running session costs a socket connect, and a cold start its server's start.

use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use wolf_core::session::protocol::EndReply;
use wolf_core::session::registry;
use wolf_core::{
    ClientOptions, CoreApi, CoreConfig, CoreError, SessionClient, SessionId, TabId, WakeFn,
};

use crate::init_lua::{INIT_LUA_ENV, INSTALLED_INIT_LUA_RELATIVE};
use crate::session_ui::{self, CoreStart, TabSession};

/// The file name of the `wolf` binary that starts session servers, beside the app's executable.
const WOLF_BIN: &str = "wolf";

/// One tab's core: a session server's client.
pub struct TabCore {
    /// The client.
    pub client: Box<SessionClient>,
    /// The session attached to, whose server outlives the tab; `None` for a server inside the app,
    /// which ends with the tab.
    pub session: Option<SessionId>,
}

/// A tab's core as [`start`] started it.
pub struct Started {
    /// The core.
    pub core: TabCore,
    /// Whether the session's server holds the tab already, a running session's or a saved one's
    /// it restored, so the tab neither seeds core with its saved tab nor rebuilds it.
    pub restored: bool,
}

impl Deref for TabCore {
    type Target = dyn CoreApi;

    fn deref(&self) -> &Self::Target {
        &*self.client
    }
}

impl TabCore {
    /// The session the tab attached to; `None` for a core in a server of the app's.
    #[must_use]
    pub fn session(&self) -> Option<SessionId> {
        self.session
    }

    /// Whether closing the tab detaches from a session that goes on, so it loses nothing and asks
    /// nothing (`specs/application-state.md#9-closing-a-window-and-quitting`).
    #[must_use]
    pub fn detaches(&self) -> bool {
        self.session().is_some()
    }

    /// Whether the server said the session ended, by this client's end or another's, a kill or a
    /// quit in its Neovim.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.client.ended()
    }

    /// Whether the connection to the session's server was lost while the session had not ended.
    #[must_use]
    pub fn connection_lost(&self) -> bool {
        !self.client.connected() && !self.client.ended()
    }

    /// Whether the client drives its session (`specs/sessions.md#the-driver`).
    #[must_use]
    pub fn is_driver(&self) -> bool {
        self.client.is_driver()
    }

    /// Makes the client its session's driver once the server takes it, which fires a wake.
    pub fn take_driver(&self) {
        self.client.take_driver();
    }

    /// Ends the session through the client's own connection
    /// (`specs/application-state.md#ending-a-session`), refused unless `force` while Neovim waits
    /// on the user, a buffer is unsaved or a terminal runs a program. The default reply, not ended
    /// and with no reason, when no answer came, logged.
    #[must_use]
    pub fn end(&self, force: bool) -> EndReply {
        self.client.end(force).unwrap_or_else(|err| {
            stderr_line!("wolf-gnome: ending the session got no answer: {err}");
            EndReply::default()
        })
    }

    /// Closes the core with its tab: detaches from a session that goes on, whether or not
    /// `unchecked`; otherwise kills its Neovim when `unchecked`, so its swap files survive, and
    /// shuts it down when not.
    pub fn close(self, unchecked: bool) {
        let Self { client, session } = self;
        match session {
            Some(_) => (*client).detach(),
            None if unchecked => (*client).kill(),
            None => log_shutdown((*client).shutdown()),
        }
    }
}

/// Logs a shutdown's error.
fn log_shutdown(result: Result<(), CoreError>) {
    if let Err(err) = result {
        stderr_line!("wolf-gnome: core shutdown error: {err}");
    }
}

/// Whether the app attaches its folder tabs to session servers, by
/// [`session_ui::attaches_sessions`] over this process's environment and executable. Read once,
/// so it holds for the whole run.
#[must_use]
pub fn attaches_sessions() -> bool {
    static ATTACHES: OnceLock<bool> = OnceLock::new();
    *ATTACHES.get_or_init(|| {
        let init_lua = std::env::var(INIT_LUA_ENV).ok();
        let installed = exe_dir().is_some_and(|dir| dir.join(INSTALLED_INIT_LUA_RELATIVE).exists());
        session_ui::attaches_sessions(wolf_beside().is_some(), init_lua.as_deref(), installed)
    })
}

/// The directory of the app's executable, which under the package's wrapper is still `bin/`.
fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

/// The executable `wolf` beside the app's executable, which starts session servers.
#[must_use]
pub fn wolf_beside() -> Option<PathBuf> {
    let wolf = exe_dir()?.join(WOLF_BIN);
    let metadata = std::fs::metadata(&wolf).ok()?;
    (metadata.is_file() && metadata.permissions().mode() & 0o111 != 0).then_some(wolf)
}

/// Starts the core of the tab whose ID is `tab`, as `how` says, with `cfg` and `wake`.
///
/// # Errors
///
/// Why no core started, as the refusal shows it.
pub fn start(how: CoreStart, cfg: CoreConfig, wake: WakeFn, tab: TabId) -> Result<Started, String> {
    match how {
        CoreStart::Served => SessionClient::start_in_process(cfg, wake, ClientOptions::default())
            .map(|client| Started {
                core: TabCore {
                    client: Box::new(client),
                    session: None,
                },
                restored: false,
            })
            .map_err(|err| format!("failed to start core: {err}")),
        CoreStart::Attach(session) => attach(session, &cfg.cwd, wake, tab)
            .map_err(|err| session_ui::session_not_opened(&cfg.cwd.to_string_lossy(), &err)),
    }
}

/// Finds or starts the session `session` names for the folder `dir`, and attaches to it as the
/// tab `tab`.
fn attach(session: TabSession, dir: &Path, wake: WakeFn, tab: TabId) -> Result<Started, String> {
    let state = wolf_core::state_dir().ok_or("no state directory: set WOLF_STATE_DIR or HOME")?;
    let (id, restored) = match session {
        TabSession::OfDirectory => {
            let wolf = wolf_beside().ok_or("no wolf beside the app")?;
            let opened = registry::open_dir(&state, &wolf, dir).map_err(|err| err.to_string())?;
            (opened.session, !opened.fresh)
        }
        TabSession::Start(id) => {
            let wolf = wolf_beside().ok_or("no wolf beside the app")?;
            registry::ensure(&state, &wolf, id, dir).map_err(|err| err.to_string())?;
            (id, true)
        }
        TabSession::Running(id) => (id, true),
    };
    let stream = registry::connect(&state, id).map_err(|err| err.to_string())?;
    let opts = ClientOptions {
        tab: Some(tab),
        ..ClientOptions::default()
    };
    let client = SessionClient::connect(stream, wake, opts).map_err(|err| err.to_string())?;
    Ok(Started {
        core: TabCore {
            client: Box::new(client),
            session: Some(id),
        },
        restored,
    })
}

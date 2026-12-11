//! One tab's core: the client of a session server, inside the app or the session's own server
//! process (`specs/application-state.md#8-one-neovim-per-tab`), and the start of one as
//! [`session_ui::core_start`] decides it. [`TabCore`] derefs to [`CoreApi`], so every widget
//! drives either alike.
//!
//! The registry calls that find or start a session, and the attach itself, block the GTK main
//! thread: a running session costs a socket connect, and a cold start its server's start. A tab
//! of another machine attaches through that machine's [`Remote`], whose relay attach and
//! launch's `ensure` block it too; [`open_remote_folder`], [`remote_running`],
//! [`ensure_remote`] and [`find_remote_session`] wait on `ssh`, and [`end`] on the session's
//! server, so their callers run them off the main thread.

use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use wolf_core::session::protocol::EndReply;
use wolf_core::session::registry;
use wolf_core::session::remote::{Remote, Remotes};
use wolf_core::session::SessionEnder;
use wolf_core::{
    ClientOptions, CoreApi, CoreConfig, CoreError, SessionClient, SessionId, TabId, WakeFn,
};

use crate::init_lua::{INIT_LUA_ENV, INSTALLED_INIT_LUA_RELATIVE};
use crate::session_ui::{self, CoreStart, TabSession};
use crate::title;

/// The file name of the `wolf` binary that starts session servers, beside the app's executable.
const WOLF_BIN: &str = "wolf";

/// One tab's core: a session server's client.
pub struct TabCore {
    /// The client.
    pub client: Box<SessionClient>,
    /// The session attached to, whose server outlives the tab; `None` for a server inside the app,
    /// which ends with the tab.
    pub session: Option<SessionId>,
    /// The machine of the session attached to, by the name given to `ssh`; `None` for this
    /// machine.
    pub machine: Option<String>,
}

/// What Open Remote Folder found or started on another machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteOpened {
    /// The folder, canonical on that machine.
    pub dir: String,
    /// The folder's session there, which a server runs.
    pub session: SessionId,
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

    /// The machine of the tab's session, by the name given to `ssh`; `None` for this machine.
    #[must_use]
    pub fn machine(&self) -> Option<&str> {
        self.machine.as_deref()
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

    /// Makes the client its session's driver once the server takes it
    /// (`specs/sessions.md#the-driver`), which fires a wake.
    pub fn take_driver(&self) {
        self.client.take_driver();
    }

    /// An ender of the session through the client's own connection, which [`end`] ends it
    /// through on any thread.
    #[must_use]
    pub fn ender(&self) -> SessionEnder {
        self.client.ender()
    }

    /// Closes the core with its tab: detaches from a session that goes on, whether or not
    /// `unchecked`; otherwise kills its Neovim when `unchecked`, so its swap files survive, and
    /// shuts it down when not.
    pub fn close(self, unchecked: bool) {
        let Self {
            client, session, ..
        } = self;
        match session {
            Some(_) => (*client).detach(),
            None if unchecked => (*client).kill(),
            None => log_shutdown((*client).shutdown()),
        }
    }
}

/// Ends a tab's session through its client's `ender`
/// (`specs/application-state.md#ending-a-session`), refused unless `force` while Neovim waits on
/// the user, a buffer is unsaved or a terminal runs a program. The default reply, not ended and
/// with no reason, when no answer came, logged. Waits for the server's answer up to the client's
/// request timeout, so call it off the main thread.
#[must_use]
pub fn end(ender: &SessionEnder, force: bool) -> EndReply {
    ender.end(force).unwrap_or_else(|err| {
        stderr_line!("wolf-gnome: ending the session got no answer: {err}");
        EndReply::default()
    })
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

/// Starts the core of the tab whose ID is `tab`, as `how` says, with `cfg` and `wake`. A tab
/// attaches to its session on `remote`'s machine when it is given, through that machine's broker
/// and relay, and on this machine otherwise.
///
/// # Errors
///
/// Why no core started, as the refusal shows it.
pub fn start(
    how: CoreStart,
    cfg: CoreConfig,
    wake: WakeFn,
    tab: TabId,
    remote: Option<Arc<Remote>>,
) -> Result<Started, String> {
    match how {
        CoreStart::Served => SessionClient::start_in_process(cfg, wake, ClientOptions::default())
            .map(|client| Started {
                core: TabCore {
                    client: Box::new(client),
                    session: None,
                    machine: None,
                },
                restored: false,
            })
            .map_err(|err| format!("failed to start core: {err}")),
        CoreStart::Attach(session) => {
            let attached = match &remote {
                Some(remote) => attach_remote(session, &cfg.cwd, wake, tab, remote),
                None => attach(session, &cfg.cwd, wake, tab),
            };
            attached.map_err(|err| {
                let machine = remote.as_deref().map(Remote::machine);
                let dir = title::located(&cfg.cwd.to_string_lossy(), machine);
                session_ui::session_not_opened(&dir, &err)
            })
        }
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
    connect(stream, id, None, wake, tab, restored)
}

/// Finds or starts on `remote`'s machine the session `session` names for the folder `dir`, a
/// path of that machine, and attaches to it through the machine's relay as the tab `tab`.
fn attach_remote(
    session: TabSession,
    dir: &Path,
    wake: WakeFn,
    tab: TabId,
    remote: &Remote,
) -> Result<Started, String> {
    let dir = dir.to_string_lossy();
    let (id, restored) = match session {
        TabSession::OfDirectory => {
            let opened = remote.open_dir(&dir).map_err(|err| err.to_string())?;
            (opened.session, !opened.fresh)
        }
        TabSession::Start(id) => {
            remote.ensure(id, &dir).map_err(|err| err.to_string())?;
            (id, true)
        }
        TabSession::Running(id) => (id, true),
    };
    let stream = remote.attach(id).map_err(|err| err.to_string())?;
    let machine = Some(remote.machine().to_owned());
    connect(stream, id, machine, wake, tab, restored)
}

/// A core attached as the tab `tab` to the session `id` on `machine`, `None` for this one, over
/// `stream`, a connection to its server.
fn connect(
    stream: UnixStream,
    id: SessionId,
    machine: Option<String>,
    wake: WakeFn,
    tab: TabId,
    restored: bool,
) -> Result<Started, String> {
    let opts = ClientOptions {
        tab: Some(tab),
        ..ClientOptions::default()
    };
    let client = SessionClient::connect(stream, wake, opts).map_err(|err| err.to_string())?;
    Ok(Started {
        core: TabCore {
            client: Box::new(client),
            session: Some(id),
            machine,
        },
        restored,
    })
}

/// Open Remote Folder's session for the typed `path` on `machine`, the name given to `ssh`: the
/// machine's broker checks that `path` names a directory there, then finds or starts its session
/// as [`registry::open_dir`] does here. Waits on `ssh` and the broker, so call it off the main
/// thread.
///
/// # Errors
///
/// Why nothing opened: what `ssh` or the broker said, or that `path` names no directory there.
pub fn open_remote_folder(
    remotes: &Remotes,
    machine: &str,
    path: &str,
) -> Result<RemoteOpened, String> {
    let remote = remotes.get(machine).map_err(|err| err.to_string())?;
    let Some(dir) = remote.check_dir(path).map_err(|err| err.to_string())? else {
        return Err(format!("{path} is not a directory on {machine}"));
    };
    let opened = remote.open_dir(&dir).map_err(|err| err.to_string())?;
    Ok(RemoteOpened {
        dir,
        session: opened.session,
    })
}

/// Whether a server runs `session` on `machine`, as its broker lists it; `None` when the machine
/// cannot be reached. Waits on `ssh` and the broker, so call it off the main thread.
#[must_use]
pub fn remote_running(remotes: &Remotes, machine: &str, session: SessionId) -> Option<bool> {
    let listed = remotes.get(machine).and_then(|remote| remote.list()).ok()?;
    Some(
        listed
            .iter()
            .any(|listing| listing.id == session && listing.running),
    )
}

/// Starts `session` on `machine` in `dir`, a path of that machine, under its ID when no server
/// runs it there, through its broker's `ensure`, which restores its saved tab. Waits on `ssh` and
/// the broker, so call it off the main thread.
///
/// # Errors
///
/// What `ssh` or the broker said.
pub fn ensure_remote(
    remotes: &Remotes,
    machine: &str,
    session: SessionId,
    dir: &str,
) -> Result<(), String> {
    remotes
        .get(machine)
        .and_then(|remote| remote.ensure(session, dir))
        .map(|_| ())
        .map_err(|err| err.to_string())
}

/// The directory of `session` on `machine`, as its broker lists it, starting a saved one there
/// under its ID through the broker's `ensure`, for a `new-` command's `--host` and `--session`.
/// `Ok(None)` when the broker lists no such session. Waits on `ssh` and the broker, so call it
/// off the main thread.
///
/// # Errors
///
/// What `ssh` or the broker said.
pub fn find_remote_session(
    remotes: &Remotes,
    machine: &str,
    session: SessionId,
) -> Result<Option<String>, String> {
    let remote = remotes.get(machine).map_err(|err| err.to_string())?;
    let listed = remote.list().map_err(|err| err.to_string())?;
    let Some(listing) = listed.into_iter().find(|listing| listing.id == session) else {
        return Ok(None);
    };
    if !listing.running {
        remote
            .ensure(session, &listing.dir)
            .map_err(|err| err.to_string())?;
    }
    Ok(Some(listing.dir))
}

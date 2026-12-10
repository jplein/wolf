//! [`SessionDaemon`]: a [`SessionServer`] serving its session on the session's socket in the
//! registry, the server `wolf internal-server` runs (`specs/sessions.md#the-server-process`).

use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use crate::api::{CoreConfig, CoreError};
use crate::ids::SessionId;
use crate::open_channel::ACCEPT_BACKOFF;
use crate::session::registry::{self, RegistryError};
use crate::session::{ServerOptions, SessionServer};
use crate::socket::{accept_until_stopped, bind_private, BindError};

/// The name of a daemon's accept thread.
const LISTEN_THREAD_NAME: &str = "wolf-sess-listen";

/// Why a [`SessionDaemon`] did not start.
#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    /// The socket could not be named or bound, or another server listens on it.
    #[error(transparent)]
    Socket(RegistryError),
    /// The session's core did not start.
    #[error(transparent)]
    Core(CoreError),
}

/// A session server listening on its session's socket under a state directory, which it hands
/// each connection it accepts.
///
/// Dropping a daemon that was not [`run`](Self::run) ends its session as dropping its
/// [`SessionServer`] does, and removes its socket.
pub struct SessionDaemon {
    /// The server, until joined.
    server: Option<SessionServer>,
    /// The session's ID.
    session: SessionId,
    /// The socket.
    socket: PathBuf,
    /// Dropping it wakes the accept thread to stop, which then removes the socket.
    stop: Option<UnixStream>,
    /// The accept thread, until joined.
    thread: Option<JoinHandle<()>>,
}

impl SessionDaemon {
    /// Starts the session `opts` names, keeping its saved state in `state_dir`, then binds its
    /// socket under `state_dir` and starts accepting.
    ///
    /// The core starts before the bind, so the socket appears only once the server can answer.
    /// `opts.state` and `opts.socket` are set here.
    ///
    /// # Errors
    ///
    /// [`DaemonError::Socket`] with [`RegistryError::PathTooLong`] before anything starts, with
    /// [`RegistryError::InUse`] when a live server holds the socket, and with
    /// [`RegistryError::Io`] when the bind fails; [`DaemonError::Core`] when the core does not
    /// start.
    pub fn start(
        state_dir: &Path,
        cfg: CoreConfig,
        mut opts: ServerOptions,
    ) -> Result<Self, DaemonError> {
        let session = opts.session;
        let socket = registry::socket_path(state_dir, session).map_err(DaemonError::Socket)?;
        opts.state = Some(state_dir.to_path_buf());
        opts.socket = Some(socket.clone());
        let server = SessionServer::start(cfg, opts).map_err(DaemonError::Core)?;
        let bound = match bind_private(&registry::sessions_dir(state_dir), &socket) {
            Ok(bound) => bound,
            Err(BindError::InUse) => {
                return Err(DaemonError::Socket(RegistryError::InUse(socket)));
            }
            Err(BindError::Io(e)) => return Err(DaemonError::Socket(RegistryError::Io(e))),
        };
        let (stop, stopped) =
            UnixStream::pair().map_err(|e| DaemonError::Socket(RegistryError::Io(e)))?;
        let connector = server.connector();
        let thread = std::thread::Builder::new()
            .name(LISTEN_THREAD_NAME.to_owned())
            .spawn(move || {
                accept_until_stopped(
                    &bound.listener,
                    &stopped,
                    ACCEPT_BACKOFF,
                    "session server",
                    |stream| {
                        connector.hand(stream);
                    },
                );
                drop(bound);
            })
            .map_err(|e| DaemonError::Socket(RegistryError::Io(e)))?;
        Ok(Self {
            server: Some(server),
            session,
            socket,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// The session's ID.
    #[must_use]
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// The socket it listens on.
    #[must_use]
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Serves until the session ends, then stops accepting and removes the socket. Returns
    /// whether the server's thread ended without a panic escaping it.
    #[must_use]
    pub fn run(mut self) -> bool {
        let clean = self.server.take().is_none_or(SessionServer::join);
        self.stop_accepting();
        clean
    }

    /// Stops the accept thread, which removes the socket, and joins it.
    fn stop_accepting(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for SessionDaemon {
    fn drop(&mut self) {
        drop(self.server.take());
        self.stop_accepting();
    }
}

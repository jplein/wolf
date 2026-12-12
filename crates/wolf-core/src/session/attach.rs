//! A tab's attach to a session, and the restart of a session whose server speaks another protocol
//! version (`specs/sessions.md#versions`), which both front-ends take: [`Host`] names where the
//! session's server runs, [`Host::connect`] attaches a client to it and [`Host::restart`] ends the
//! session and starts it again under its ID.

use std::path::Path;

use crate::ids::SessionId;
use crate::session::protocol::EndReply;
use crate::session::registry::{self, RegistryError};
use crate::session::remote::{Remote, RemoteError};
use crate::session::{ClientOptions, SessionClient, SessionError};
use crate::shared::WakeFn;

/// Where a session's server runs.
#[derive(Clone, Copy)]
pub enum Host<'a> {
    /// This machine: the registry under `state_dir`, whose servers start with `wolf`, `None` when
    /// the application has none.
    Local {
        /// The state directory of the sessions' sockets and saved state.
        state_dir: &'a Path,
        /// The `wolf` binary that starts a server.
        wolf: Option<&'a Path>,
    },
    /// Another machine, through its broker and relay.
    Remote(&'a Remote),
}

/// What goes wrong attaching a client to a session or restarting it.
#[derive(Debug, thiserror::Error)]
pub enum AttachError {
    /// The connection or the hello failed, the server's version among them.
    #[error(transparent)]
    Session(#[from] SessionError),
    /// The session's socket could not be reached, or its restart failed on this machine.
    #[error(transparent)]
    Registry(#[from] RegistryError),
    /// The machine, its broker or the relay failed.
    #[error(transparent)]
    Remote(#[from] RemoteError),
    /// A restart on this machine with no `wolf` to start the session's server with.
    #[error("no wolf beside the application to start the session with")]
    NoWolf,
}

impl AttachError {
    /// Whether the session's server speaks another protocol version, which [`Host::restart`]
    /// mends.
    #[must_use]
    pub fn other_version(&self) -> bool {
        matches!(self, Self::Session(SessionError::Version { .. }))
    }
}

impl Host<'_> {
    /// A client of `session`'s server, attached with `wake` and `opts`: over its socket on this
    /// machine, through the relay on another.
    ///
    /// # Errors
    ///
    /// [`AttachError::Session`] of [`SessionError::Version`] when the server speaks another
    /// protocol version, and any error of reaching the server or of its hello.
    pub fn connect(
        self,
        session: SessionId,
        wake: WakeFn,
        opts: ClientOptions,
    ) -> Result<SessionClient, AttachError> {
        let stream = match self {
            Host::Local { state_dir, .. } => registry::connect(state_dir, session)?,
            Host::Remote(remote) => remote.attach(session)?,
        };
        Ok(SessionClient::connect(stream, wake, opts)?)
    }

    /// Ends `session` and starts it again under its ID with its saved tab, refusing as `end` does
    /// unless `force`: [`registry::restart`] on this machine, [`Remote::restart`] on another. The
    /// answer is the server's `ended`, a refused one included.
    ///
    /// # Errors
    ///
    /// [`AttachError::NoWolf`] on this machine with no `wolf`, and those of the restart.
    pub fn restart(self, session: SessionId, force: bool) -> Result<EndReply, AttachError> {
        match self {
            Host::Local { state_dir, wolf } => {
                let wolf = wolf.ok_or(AttachError::NoWolf)?;
                Ok(registry::restart(state_dir, wolf, session, force)?)
            }
            Host::Remote(remote) => Ok(remote.restart(session, force)?),
        }
    }
}

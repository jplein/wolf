//! [`Unattached`]: a connection to a session's server whose hello attaches nothing, over which
//! the `wolf` command describes a session, opens a file in it and ends it
//! (`specs/sessions.md#unattached-connections`).
//!
//! Its hello claims no driver, touches no socket and is sent no snapshot, so asking a session
//! a question changes neither who drives it nor which session Open Folder picks. `describe` and
//! `open` are not frozen: send them only when [`Unattached::hello`] names this build's
//! [`PROTOCOL_VERSION`](crate::session::protocol::PROTOCOL_VERSION).

use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::ids::SessionId;
use crate::session::protocol::{ClientMessage, End, EndReply, HelloReply, ServerMessage};
use crate::session::registry::{self, RegistryError, IDENTIFY_TIMEOUT};
use crate::session::{
    hello, receive, send, SessionError, IDENTIFY_PROTOCOL, REQUEST_TIMEOUT_DEFAULT,
};
use crate::socket::{probe, Probe};

/// A connection to a running session's server that attached nothing, with the server's answer
/// to its hello.
#[derive(Debug)]
pub struct Unattached {
    stream: UnixStream,
    hello: HelloReply,
}

impl Unattached {
    /// Connects to `session`'s server under `state_dir` with a hello that attaches nothing, and
    /// reads its answer within [`IDENTIFY_TIMEOUT`]. `Ok(None)` when no live server answers on
    /// the session's socket, a stale socket being removed, and when the server that answers runs
    /// another session whose socket has the same name.
    ///
    /// # Errors
    ///
    /// [`RegistryError::PathTooLong`] for a socket path over the limit, [`RegistryError::Io`] for
    /// a connect that fails otherwise, and [`RegistryError::Session`] when the answer fails.
    pub fn connect(
        state_dir: &Path,
        session: SessionId,
    ) -> Result<Option<Unattached>, RegistryError> {
        let socket = registry::socket_path(state_dir, session)?;
        let mut stream = match probe(&socket) {
            Probe::Live(stream) => stream,
            Probe::Absent | Probe::Stale => return Ok(None),
            Probe::Other(e) => return Err(RegistryError::Io(e)),
        };
        stream.set_read_timeout(Some(IDENTIFY_TIMEOUT))?;
        send(&mut stream, &hello(IDENTIFY_PROTOCOL, None))?;
        let hello = match receive(&mut stream)? {
            ServerMessage::Hello(reply) => reply,
            other => return Err(unexpected("a hello", &other).into()),
        };
        if hello.session != session {
            return Ok(None);
        }
        Ok(Some(Unattached { stream, hello }))
    }

    /// The server's answer to the hello: its clients, directory, programs and version.
    #[must_use]
    pub fn hello(&self) -> &HelloReply {
        &self.hello
    }

    /// Asks whether the session holds a modified buffer, reading the answer within
    /// [`REQUEST_TIMEOUT_DEFAULT`]: `None` when the session's Neovim gave no answer.
    ///
    /// # Errors
    ///
    /// [`SessionError::Io`] when the connection fails or the answer is late,
    /// [`SessionError::Closed`] when it ends first, and [`SessionError::Protocol`] for another
    /// answer.
    pub fn describe(&mut self) -> Result<Option<bool>, SessionError> {
        self.stream
            .set_read_timeout(Some(REQUEST_TIMEOUT_DEFAULT))?;
        send(&mut self.stream, &ClientMessage::Describe)?;
        match receive(&mut self.stream)? {
            ServerMessage::Described { unsaved } => Ok(unsaved),
            other => Err(unexpected("describe", &other)),
        }
    }

    /// Opens `path`, absolute, in the session's panes, and reads the server's `opened` within
    /// [`REQUEST_TIMEOUT_DEFAULT`]. With `wait`, [`wait_ended`](Self::wait_ended) then reads how
    /// the wait ended.
    ///
    /// # Errors
    ///
    /// As [`describe`](Self::describe).
    pub fn open(&mut self, path: &Path, wait: bool) -> Result<(), SessionError> {
        self.stream
            .set_read_timeout(Some(REQUEST_TIMEOUT_DEFAULT))?;
        let open = ClientMessage::Open {
            path: path.to_path_buf(),
            wait,
        };
        send(&mut self.stream, &open)?;
        match receive(&mut self.stream)? {
            ServerMessage::Opened => Ok(()),
            other => Err(unexpected("open", &other)),
        }
    }

    /// Reads, with no timeout, until the wait of an [`open`](Self::open) with `wait` ends, and
    /// returns its status.
    ///
    /// # Errors
    ///
    /// [`SessionError::Io`] when the connection fails, and [`SessionError::Closed`] when it ends
    /// first, as when the session ends.
    pub fn wait_ended(&mut self) -> Result<i32, SessionError> {
        self.stream.set_read_timeout(None)?;
        loop {
            if let ServerMessage::WaitEnded { status, .. } = receive(&mut self.stream)? {
                return Ok(status);
            }
        }
    }

    /// Sends `end` with `force`, and reads past every other message, within
    /// [`REQUEST_TIMEOUT_DEFAULT`] each, until the server's `ended` answer.
    ///
    /// # Errors
    ///
    /// [`SessionError::Io`] when the connection fails or an answer is late, and
    /// [`SessionError::Closed`] when it ends first.
    pub fn end(mut self, force: bool) -> Result<EndReply, SessionError> {
        self.stream
            .set_read_timeout(Some(REQUEST_TIMEOUT_DEFAULT))?;
        send(&mut self.stream, &ClientMessage::End(End { force }))?;
        loop {
            if let ServerMessage::Ended(reply) = receive(&mut self.stream)? {
                return Ok(reply);
            }
        }
    }
}

/// The error of a server that answered `what` with `answer`.
fn unexpected(what: &str, answer: &ServerMessage) -> SessionError {
    SessionError::Protocol(format!("a server answered {what} with {answer:?}"))
}

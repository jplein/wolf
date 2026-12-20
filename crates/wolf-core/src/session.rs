//! Sessions: the session protocol, an in-process server endpoint, [`SessionServer`], the
//! [`registry`] of the session servers' sockets, [`SessionDaemon`], which serves a session on its
//! socket, the saved-state store, [`SessionStore`], the listing of running and saved sessions,
//! [`list_sessions`] and [`find_session`], [`describe_session`], the client, [`SessionClient`], with its [`Replica`] and its [`SessionEnder`], and
//! [`Unattached`], a connection that attaches nothing, for the `wolf` command, [`remote`], a
//! client's channels to another machine, whose `wolf internal-broker` serves [`broker`], and
//! [`attach`], a front-end's attach to a session and the restart of one of another version.
//! `specs/sessions.md` is the contract.
//!
//! A server owns a [`WolfCore`](crate::WolfCore) on a thread of its own and serves it to any
//! number of clients, each over a Unix stream it is handed. A [`SessionDaemon`] binds the
//! session's socket and hands the server each connection it accepts, for `wolf
//! internal-server`. A client satisfies [`CoreApi`](crate::CoreApi), as a
//! [`WolfCore`](crate::WolfCore) does, so a front-end makes on its client the calls core's tests
//! make on a core.
//!
//! The crate root re-exports [`SessionClient`], [`SessionServer`], [`ClientOptions`],
//! [`ServerOptions`] and [`SessionError`]; everything else here is reached by its path.

pub mod attach;
pub mod broker;
pub mod protocol;
pub mod registry;
pub mod remote;
pub mod wire;

mod client;
mod daemon;
mod replica;
pub(crate) mod searches;
mod server;
pub(crate) mod store;
mod unattached;

use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use client::{SessionClient, SessionEnder};
pub use daemon::{DaemonError, SessionDaemon};
pub use replica::Replica;
pub use server::SessionServer;
pub(crate) use server::Tap;
pub use store::{SavedSession, SessionStore};
pub use unattached::Unattached;

use crate::ids::{SessionId, TabId};
use protocol::{
    ClientInfo, ClientMessage, End, EndReply, Hello, HelloReply, ServerMessage, PROTOCOL_VERSION,
};
use registry::RegistryError;

/// How long a client waits for a request's reply by default: past the longest wait any server
/// call makes by default, a Neovim start.
pub const REQUEST_TIMEOUT_DEFAULT: Duration = Duration::from_secs(30);

/// How many bytes of editor records and published changes a server queues for a client by
/// default before it resynchronizes the client instead.
pub const BACKLOG_DEFAULT: usize = 16 * 1024 * 1024;

/// How often a server built with debug assertions sends each attached client a `digest` by
/// default (`specs/sessions.md#divergence`).
pub const DIGEST_INTERVAL: Duration = Duration::from_secs(2);

/// The most bytes a server puts in one `file_search` frame by default, past which it splits an
/// update across frames (`specs/sessions.md#searches`).
pub const SEARCH_FRAME_DEFAULT: usize = 4 * 1024 * 1024;

/// Errors of the session protocol and its connections.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The connection failed.
    #[error("session connection: {0}")]
    Io(#[from] io::Error),
    /// A message that does not decode, or one out of turn.
    #[error("session protocol: {0}")]
    Protocol(String),
    /// The server speaks another protocol version.
    #[error("the session server speaks protocol {server}, this client {PROTOCOL_VERSION}")]
    Version {
        /// The server's version.
        server: u32,
    },
    /// The connection ended.
    #[error("the session connection closed")]
    Closed,
    /// The server's core answered an error.
    #[error("the session server: {0}")]
    Remote(String),
}

/// How a [`SessionClient`] connects.
#[derive(Clone, Debug)]
pub struct ClientOptions {
    /// How long a request waits for its reply before it answers its fallback.
    pub request_timeout: Duration,
    /// The tab the client shows the session in, which its hello carries.
    pub tab: Option<TabId>,
    /// The client's machine, which its hello carries.
    pub machine: String,
    /// A test's seam: the protocol version the client's hello names, which the server's answer
    /// must name too, [`PROTOCOL_VERSION`] by default. No front-end sets another.
    pub protocol: u32,
}

impl Default for ClientOptions {
    /// [`REQUEST_TIMEOUT_DEFAULT`], no tab, this host's name and [`PROTOCOL_VERSION`].
    fn default() -> Self {
        Self {
            request_timeout: REQUEST_TIMEOUT_DEFAULT,
            tab: None,
            machine: host_name(),
            protocol: PROTOCOL_VERSION,
        }
    }
}

/// How a [`SessionServer`] serves its session.
#[derive(Clone, Debug)]
pub struct ServerOptions {
    /// The bytes of editor records and published changes queued for a client past which it is
    /// resynchronized.
    pub backlog: usize,
    /// The session's ID.
    pub session: SessionId,
    /// The state directory whose `wolf.sqlite` holds the session's saved state: the server
    /// restores the row of its ID at start, writes the tab as it changes, with its directory's
    /// project state beside the row, and deletes the row when the session ends. `None` keeps no
    /// saved state.
    pub state: Option<PathBuf>,
    /// The socket whose modification time the server sets as each client attaches, by which the
    /// [`registry`] finds a directory's most recently used session.
    pub socket: Option<PathBuf>,
    /// A test's seam: the name of a [`Call`](protocol::Call) variant whose handling panics,
    /// matched against the leading identifier of the call's `Debug` form. The `wolf` binary
    /// never sets it.
    pub panic_on: Option<String>,
    /// A test's seam: the protocol version the server speaks, [`PROTOCOL_VERSION`] by default.
    /// The `wolf` binary never sets another.
    pub protocol: u32,
    /// How often the server sends each attached client a `digest` of its fold state and
    /// published snapshot, which a client that disagrees resynchronizes on
    /// (`specs/sessions.md#divergence`). `None` sends none.
    pub digest: Option<Duration>,
    /// A test's seam: the most bytes the server puts in one `file_search` frame, past which it
    /// splits an update across frames, [`SEARCH_FRAME_DEFAULT`] by default and never more than
    /// [`wire::MAX_FRAME`]. The `wolf` binary never sets another.
    pub search_frame: usize,
}

impl Default for ServerOptions {
    /// [`BACKLOG_DEFAULT`], a random ID, no saved state, socket or panic, [`PROTOCOL_VERSION`],
    /// a digest every [`DIGEST_INTERVAL`] in a build with debug assertions, none otherwise, and
    /// [`SEARCH_FRAME_DEFAULT`].
    fn default() -> Self {
        Self {
            backlog: BACKLOG_DEFAULT,
            session: SessionId::random(),
            state: None,
            socket: None,
            panic_on: None,
            protocol: PROTOCOL_VERSION,
            digest: cfg!(debug_assertions).then_some(DIGEST_INTERVAL),
            search_frame: SEARCH_FRAME_DEFAULT,
        }
    }
}

/// One session [`list_sessions`] lists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionListing {
    /// The session's ID.
    pub id: SessionId,
    /// The session's directory.
    pub dir: String,
    /// Whether a server runs the session; `false` for a saved session.
    pub running: bool,
}

/// Every session of `state_dir`: those a server runs, as [`registry::list`] finds them, then the
/// saved ones, a `session_state` row no listed server runs, most recently saved first. The
/// session of a tab whose server runs inside its application lists as saved, since the
/// application's store writes its row.
#[must_use]
pub fn list_sessions(state_dir: &Path) -> Vec<SessionListing> {
    let mut listed: Vec<SessionListing> = registry::list(state_dir)
        .into_iter()
        .map(|found| SessionListing {
            id: found.hello.session,
            dir: found.hello.dir,
            running: true,
        })
        .collect();
    let saved: Vec<SessionListing> = SessionStore::open(state_dir)
        .sessions()
        .into_iter()
        .filter(|(id, _)| !listed.iter().any(|running| running.id == *id))
        .map(|(id, dir)| SessionListing {
            id,
            dir,
            running: false,
        })
        .collect();
    listed.extend(saved);
    listed
}

/// Session `id` of `state_dir`: running when its server answers [`Unattached::connect`], with the
/// directory the server's hello names, else saved when a `session_state` row holds it, with the
/// row's directory, else `None`.
#[must_use]
pub fn find_session(state_dir: &Path, id: SessionId) -> Option<SessionListing> {
    if let Ok(Some(found)) = Unattached::connect(state_dir, id) {
        return Some(SessionListing {
            id,
            dir: found.hello().dir.clone(),
            running: true,
        });
    }
    SessionStore::open(state_dir)
        .sessions()
        .into_iter()
        .find(|(saved, _)| *saved == id)
        .map(|(id, dir)| SessionListing {
            id,
            dir,
            running: false,
        })
}

/// A session as `get-session` reports it (`specs/wolf-command.md#3-commands`), which
/// [`describe_session`] reads and the broker's `describe` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionDescription {
    /// The session's directory: its server's hello's when one runs it, else its row's.
    pub dir: String,
    /// Whether a server runs the session; `false` for a saved session.
    pub running: bool,
    /// The protocol version its server answered the hello with; `None` for a saved session.
    pub protocol: Option<u32>,
    /// Whether its Neovim holds a modified buffer: `None` while Neovim gives no answer or when its
    /// server speaks another protocol version, and `Some(false)` for a saved session.
    pub unsaved: Option<bool>,
    /// The program each of its terminals runs other than its shell; none for a saved session.
    pub programs: Vec<String>,
    /// The clients attached to it; none for a saved session.
    pub clients: Vec<ClientInfo>,
}

/// Session `id` of `state_dir`, as `get-session` reports it: from its server's answer to a hello
/// over an [`Unattached`] connection when one answers, asked [`Unattached::describe`] only when
/// it speaks this build's [`PROTOCOL_VERSION`], else from its `session_state` row, else `None`.
///
/// # Errors
///
/// Those of [`Unattached::connect`], and its `describe`'s as [`RegistryError::Session`].
pub fn describe_session(
    state_dir: &Path,
    id: SessionId,
) -> Result<Option<SessionDescription>, RegistryError> {
    let Some(mut unattached) = Unattached::connect(state_dir, id)? else {
        let rows = SessionStore::open(state_dir).sessions();
        let saved = rows.into_iter().find(|(saved, _)| *saved == id);
        return Ok(saved.map(|(_, dir)| SessionDescription {
            dir,
            running: false,
            protocol: None,
            unsaved: Some(false),
            programs: Vec::new(),
            clients: Vec::new(),
        }));
    };
    let speaks_ours = unattached.hello().protocol == PROTOCOL_VERSION;
    let unsaved = if speaks_ours {
        unattached.describe()?
    } else {
        None
    };
    let hello = unattached.hello().clone();
    Ok(Some(SessionDescription {
        dir: hello.dir,
        running: true,
        protocol: Some(hello.protocol),
        unsaved,
        programs: hello.programs,
        clients: hello.clients,
    }))
}

/// The protocol version of [`identify`]'s hello, which no server speaks, so the server answers
/// it and attaches nothing.
const IDENTIFY_PROTOCOL: u32 = 0;

/// Sends a hello of a version no server speaks on `stream` and returns the server's answer,
/// whatever its version. The server attaches nothing, so identifying a session neither sends it
/// a snapshot nor marks it used.
///
/// # Errors
///
/// [`SessionError::Io`] when the connection fails, [`SessionError::Closed`] when it ends first,
/// and [`SessionError::Protocol`] when the answer does not decode or is not a hello.
pub fn identify(mut stream: UnixStream) -> Result<HelloReply, SessionError> {
    send(&mut stream, &hello(IDENTIFY_PROTOCOL, None))?;
    match receive(&mut stream)? {
        ServerMessage::Hello(reply) => Ok(reply),
        other => Err(SessionError::Protocol(format!(
            "a server answered a hello with {other:?}"
        ))),
    }
}

/// Sends [`identify`]'s hello and `end` on `stream`, reads past every other message, and returns
/// the server's `ended` answer, whatever its version. The hello attaches nothing, so ending a
/// session this way claims no driver.
///
/// # Errors
///
/// As [`identify`].
pub fn end_session(mut stream: UnixStream, force: bool) -> Result<EndReply, SessionError> {
    for message in [
        hello(IDENTIFY_PROTOCOL, None),
        ClientMessage::End(End { force }),
    ] {
        send(&mut stream, &message)?;
    }
    loop {
        if let ServerMessage::Ended(reply) = receive(&mut stream)? {
            return Ok(reply);
        }
    }
}

/// This client's hello of version `protocol`, for `tab`.
fn hello(protocol: u32, tab: Option<TabId>) -> ClientMessage {
    ClientMessage::Hello(Hello {
        machine: host_name(),
        protocol,
        tab,
    })
}

/// Encodes `message` and writes it as one frame.
fn send(stream: &mut UnixStream, message: &ClientMessage) -> Result<(), SessionError> {
    wire::write_frame(stream, &message.encode()?)?;
    Ok(())
}

/// Reads and decodes the next message; [`SessionError::Closed`] at the end of the stream.
fn receive(stream: &mut UnixStream) -> Result<ServerMessage, SessionError> {
    match wire::read_frame(stream) {
        Ok(value) => ServerMessage::decode(value),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Err(SessionError::Closed),
        Err(e) => Err(SessionError::Io(e)),
    }
}

/// This host's name, empty when it cannot be read.
fn host_name() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` is valid for its whole length, which is the length passed.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return String::new();
    }
    let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..len]).into_owned()
}

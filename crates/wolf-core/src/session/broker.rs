//! The broker of `wolf internal-broker` (`specs/sessions.md#the-broker`): its messages, which a
//! [`Remote`](crate::session::remote::Remote) sends and reads over a channel, and [`serve`], which
//! answers them from this machine's state directory.
//!
//! The broker's hello, `broker`, is frozen across versions, so a client of any version reads the
//! broker's [`PROTOCOL_VERSION`]. Every other message may change with it.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use rmpv::Value;
use serde::{Deserialize, Serialize};

use crate::ids::SessionId;
use crate::session::protocol::{message, split, unknown, EndReply, PROTOCOL_VERSION};
use crate::session::registry::{self, Opened};
use crate::session::remote::READY;
use crate::session::wire::{self, from_value, to_value};
use crate::session::Unattached;
use crate::session::{describe_session, find_session, list_sessions, SessionDescription};
use crate::session::{SessionError, SessionListing, SessionStore};

/// A request a client sends the broker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrokerRequest {
    /// `list`: every session of the broker's state directory.
    List,
    /// `open_dir`: the session of `dir`, found or started as Open Folder finds it.
    OpenDir {
        /// The directory, relative to the broker's working directory or absolute.
        dir: String,
    },
    /// `end`: ends `session`, through its server, or by deleting its saved row.
    End {
        /// The session.
        session: SessionId,
        /// Whether to end it whatever it holds.
        force: bool,
    },
    /// `check_dir`: whether `path` names a directory.
    CheckDir {
        /// The path as typed: absolute, relative to the broker's working directory, or under `~`.
        path: String,
    },
    /// `restart`: ends `session` and starts it again under its ID, as [`registry::restart`] does.
    Restart {
        /// The session.
        session: SessionId,
        /// Whether to end it whatever it holds.
        force: bool,
    },
    /// `describe`: `session`, as [`describe_session`] describes it.
    Describe {
        /// The session.
        session: SessionId,
    },
    /// `ensure`: starts `session`'s server in `dir` under its ID when none runs it, as
    /// [`registry::ensure`] does.
    Ensure {
        /// The session.
        session: SessionId,
        /// The directory the server starts in, relative to the broker's working directory or
        /// absolute.
        dir: String,
    },
}

/// A message the broker sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrokerReply {
    /// `broker`, the broker's first message after its ready line. Frozen.
    Hello {
        /// The protocol version the broker speaks.
        protocol: u32,
    },
    /// `listed`, the answer to `list`.
    Listed {
        /// The sessions, as [`list_sessions`] lists them.
        sessions: Vec<SessionListing>,
    },
    /// `opened_dir`, the answer to `open_dir`.
    OpenedDir(Opened),
    /// `ended`, the answer to `end` and `restart`.
    Ended(EndReply),
    /// `checked_dir`, the answer to `check_dir`.
    CheckedDir {
        /// The path, canonical, when it names a directory.
        dir: Option<String>,
    },
    /// `described`, the answer to `describe`: `None` when no server runs the session and no row
    /// saves it.
    Described(Option<SessionDescription>),
    /// `ensured`, the answer to `ensure`.
    Ensured {
        /// Whether the broker started the session's server.
        started: bool,
    },
    /// `failed`, the answer to a request that failed or does not decode.
    Failed {
        /// Why it failed.
        message: String,
    },
}

/// The body of `broker`.
#[derive(Serialize, Deserialize)]
struct HelloBody {
    protocol: u32,
}

/// The body of `listed`.
#[derive(Serialize, Deserialize)]
struct ListedBody {
    sessions: Vec<SessionListing>,
}

/// The body of `open_dir`.
#[derive(Serialize, Deserialize)]
struct OpenDirBody {
    dir: String,
}

/// The body of `end` and `restart`.
#[derive(Serialize, Deserialize)]
struct SessionBody {
    session: SessionId,
    force: bool,
}

/// The body of `describe`.
#[derive(Serialize, Deserialize)]
struct DescribeBody {
    session: SessionId,
}

/// The body of `check_dir`.
#[derive(Serialize, Deserialize)]
struct CheckDirBody {
    path: String,
}

/// The body of `checked_dir`.
#[derive(Serialize, Deserialize)]
struct CheckedDirBody {
    dir: Option<String>,
}

/// The body of `ensure`.
#[derive(Serialize, Deserialize)]
struct EnsureBody {
    session: SessionId,
    dir: String,
}

/// The body of `ensured`.
#[derive(Serialize, Deserialize)]
struct EnsuredBody {
    started: bool,
}

/// The body of `failed`.
#[derive(Serialize, Deserialize)]
struct FailedBody {
    message: String,
}

impl BrokerRequest {
    /// The request as `[name, body]`.
    ///
    /// # Errors
    ///
    /// [`SessionError::Protocol`] when a field does not serialize.
    pub fn encode(&self) -> Result<Value, SessionError> {
        let (name, body) = match self {
            Self::List => ("list", Value::Nil),
            Self::OpenDir { dir } => ("open_dir", to_value(&OpenDirBody { dir: dir.clone() })?),
            Self::End { session, force } => (
                "end",
                to_value(&SessionBody {
                    session: *session,
                    force: *force,
                })?,
            ),
            Self::CheckDir { path } => {
                ("check_dir", to_value(&CheckDirBody { path: path.clone() })?)
            }
            Self::Restart { session, force } => (
                "restart",
                to_value(&SessionBody {
                    session: *session,
                    force: *force,
                })?,
            ),
            Self::Describe { session } => {
                ("describe", to_value(&DescribeBody { session: *session })?)
            }
            Self::Ensure { session, dir } => (
                "ensure",
                to_value(&EnsureBody {
                    session: *session,
                    dir: dir.clone(),
                })?,
            ),
        };
        Ok(message(name, body))
    }

    /// The request `value` holds.
    ///
    /// # Errors
    ///
    /// [`SessionError::Protocol`] for a value that is not `[name, body]`, an unknown name, or a
    /// body that does not decode.
    pub fn decode(value: Value) -> Result<Self, SessionError> {
        let (name, body) = split(value)?;
        Ok(match name.as_str() {
            "list" => Self::List,
            "open_dir" => {
                let OpenDirBody { dir } = from_value(body)?;
                Self::OpenDir { dir }
            }
            "end" => {
                let SessionBody { session, force } = from_value(body)?;
                Self::End { session, force }
            }
            "check_dir" => {
                let CheckDirBody { path } = from_value(body)?;
                Self::CheckDir { path }
            }
            "restart" => {
                let SessionBody { session, force } = from_value(body)?;
                Self::Restart { session, force }
            }
            "describe" => {
                let DescribeBody { session } = from_value(body)?;
                Self::Describe { session }
            }
            "ensure" => {
                let EnsureBody { session, dir } = from_value(body)?;
                Self::Ensure { session, dir }
            }
            other => return Err(unknown(other)),
        })
    }
}

impl BrokerReply {
    /// The message as `[name, body]`.
    ///
    /// # Errors
    ///
    /// [`SessionError::Protocol`] when a field does not serialize.
    pub fn encode(&self) -> Result<Value, SessionError> {
        let (name, body) = match self {
            Self::Hello { protocol } => (
                "broker",
                to_value(&HelloBody {
                    protocol: *protocol,
                })?,
            ),
            Self::Listed { sessions } => (
                "listed",
                to_value(&ListedBody {
                    sessions: sessions.clone(),
                })?,
            ),
            Self::OpenedDir(opened) => ("opened_dir", to_value(opened)?),
            Self::Ended(reply) => ("ended", to_value(reply)?),
            Self::CheckedDir { dir } => (
                "checked_dir",
                to_value(&CheckedDirBody { dir: dir.clone() })?,
            ),
            Self::Described(description) => ("described", to_value(description)?),
            Self::Ensured { started } => ("ensured", to_value(&EnsuredBody { started: *started })?),
            Self::Failed { message } => (
                "failed",
                to_value(&FailedBody {
                    message: message.clone(),
                })?,
            ),
        };
        Ok(message(name, body))
    }

    /// The message `value` holds.
    ///
    /// # Errors
    ///
    /// [`SessionError::Protocol`] for a value that is not `[name, body]`, an unknown name, or a
    /// body that does not decode.
    pub fn decode(value: Value) -> Result<Self, SessionError> {
        let (name, body) = split(value)?;
        Ok(match name.as_str() {
            "broker" => {
                let HelloBody { protocol } = from_value(body)?;
                Self::Hello { protocol }
            }
            "listed" => {
                let ListedBody { sessions } = from_value(body)?;
                Self::Listed { sessions }
            }
            "opened_dir" => Self::OpenedDir(from_value(body)?),
            "ended" => Self::Ended(from_value(body)?),
            "checked_dir" => {
                let CheckedDirBody { dir } = from_value(body)?;
                Self::CheckedDir { dir }
            }
            "described" => Self::Described(from_value(body)?),
            "ensured" => {
                let EnsuredBody { started } = from_value(body)?;
                Self::Ensured { started }
            }
            "failed" => {
                let FailedBody { message } = from_value(body)?;
                Self::Failed { message }
            }
            other => return Err(unknown(other)),
        })
    }
}

/// Serves the broker on `input` and `output` for `state_dir`, starting a server with `wolf`:
/// writes [`READY`] and a newline, then the `broker` hello, then answers each request frame in
/// turn until `input` ends. A frame that does not decode as a request is answered `failed`.
///
/// # Errors
///
/// A write that fails, and a read that fails other than at a frame's boundary.
pub fn serve<R: Read, W: Write>(
    input: &mut R,
    output: &mut W,
    state_dir: &Path,
    wolf: &Path,
) -> io::Result<()> {
    output.write_all(READY.as_bytes())?;
    output.write_all(b"\n")?;
    output.flush()?;
    reply(
        output,
        &BrokerReply::Hello {
            protocol: PROTOCOL_VERSION,
        },
    )?;
    loop {
        let value = match wire::read_frame(input) {
            Ok(value) => value,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        };
        let answer = match BrokerRequest::decode(value) {
            Ok(request) => answer(request, state_dir, wolf),
            Err(e) => failed(e),
        };
        reply(output, &answer)?;
    }
}

/// Writes `answer` as one frame and flushes it.
fn reply<W: Write>(output: &mut W, answer: &BrokerReply) -> io::Result<()> {
    let value = answer.encode().map_err(io::Error::other)?;
    wire::write_frame(output, &value)?;
    output.flush()
}

/// The answer to `request`.
fn answer(request: BrokerRequest, state_dir: &Path, wolf: &Path) -> BrokerReply {
    match request {
        BrokerRequest::List => BrokerReply::Listed {
            sessions: list_sessions(state_dir),
        },
        BrokerRequest::OpenDir { dir } => {
            match registry::open_dir(state_dir, wolf, Path::new(&dir)) {
                Ok(opened) => BrokerReply::OpenedDir(opened),
                Err(e) => failed(e),
            }
        }
        BrokerRequest::End { session, force } => end(state_dir, session, force),
        BrokerRequest::CheckDir { path } => BrokerReply::CheckedDir {
            dir: check_dir(&path),
        },
        BrokerRequest::Restart { session, force } => {
            match registry::restart(state_dir, wolf, session, force) {
                Ok(reply) => BrokerReply::Ended(reply),
                Err(e) => failed(e),
            }
        }
        BrokerRequest::Describe { session } => match describe_session(state_dir, session) {
            Ok(description) => BrokerReply::Described(description),
            Err(e) => failed(e),
        },
        BrokerRequest::Ensure { session, dir } => {
            match registry::ensure(state_dir, wolf, session, Path::new(&dir)) {
                Ok(started) => BrokerReply::Ensured { started },
                Err(e) => failed(e),
            }
        }
    }
}

/// Ends `session`: through its server when one runs it, else, for a saved session, by deleting
/// its row.
fn end(state_dir: &Path, session: SessionId, force: bool) -> BrokerReply {
    match Unattached::connect(state_dir, session) {
        Ok(Some(unattached)) => match unattached.end(force) {
            Ok(reply) => BrokerReply::Ended(reply),
            Err(e) => failed(e),
        },
        Ok(None) => {
            let saved = find_session(state_dir, session).is_some_and(|found| !found.running);
            if !saved {
                return failed(format!("no session {session} is running or saved"));
            }
            SessionStore::open(state_dir).delete(session);
            BrokerReply::Ended(EndReply {
                ended: true,
                ..EndReply::default()
            })
        }
        Err(e) => failed(e),
    }
}

/// `failed`, with `error` as its message.
fn failed(error: impl ToString) -> BrokerReply {
    BrokerReply::Failed {
        message: error.to_string(),
    }
}

/// `path`, canonical, when it names a directory.
fn check_dir(path: &str) -> Option<String> {
    match std::fs::canonicalize(expand_home(path)) {
        Ok(canonical) if canonical.is_dir() => canonical.to_str().map(str::to_owned),
        _ => None,
    }
}

/// `path` with a leading `~` alone, or `~/`, taken for `HOME`; any other path as given.
fn expand_home(path: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match (path.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(path),
    }
}

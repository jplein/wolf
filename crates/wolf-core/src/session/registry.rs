//! The registry of the session servers on this machine: their sockets in [`sessions_dir`], how a
//! client lists and finds them, and how it starts one (`specs/sessions.md#the-registry`).
//!
//! A socket is named for its session's ID ([`socket_name`]), and its log sits beside it. A listing
//! identifies each server with a hello that attaches nothing, and removes a stale socket by the
//! open channel's rule. A directory's session is the one whose socket a client attached to last,
//! since a server sets its socket's modification time at each attach. Finding a directory's
//! session, or starting one, runs under a lock file of that directory in [`sessions_dir`].

use std::ffi::{CString, OsStr};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::ids::SessionId;
use crate::open_channel::OPEN_SOCKET_PATH_MAX;
use crate::session::protocol::{EndReply, HelloReply};
use crate::session::store::SessionStore;
use crate::session::{identify, SessionError, Unattached, REQUEST_TIMEOUT_DEFAULT};
use crate::socket::{probe, Probe};
use crate::state::{ensure_private_dir, swap_dir_name};
use crate::terminal::launch_env_undo;

/// The directory of the session servers' sockets, their logs and the find-or-create locks, under
/// the state directory.
pub const SESSIONS_DIR: &str = "sessions";

/// How many hex digits of a session's ID name its socket, so that a socket path stays under
/// [`OPEN_SOCKET_PATH_MAX`].
pub const SOCKET_NAME_LEN: usize = 12;

/// How long a listing waits for each server's answer to its hello, which waits behind any
/// request the server is carrying out.
pub const IDENTIFY_TIMEOUT: Duration = REQUEST_TIMEOUT_DEFAULT;

/// How long [`restart`] waits for an ended session's server to stop answering on its socket.
pub const RESTART_WAIT: Duration = REQUEST_TIMEOUT_DEFAULT;

/// How often [`restart`] probes an ended session's socket.
const RESTART_POLL: Duration = Duration::from_millis(50);

/// The suffix of a socket's log, beside it.
const LOG_SUFFIX: &str = ".log";

/// The suffix of a directory's find-or-create lock.
const LOCK_SUFFIX: &str = ".lock";

/// The mode of a session server's log and of a lock file: their owner's alone.
const PRIVATE_FILE_MODE: u32 = 0o600;

/// What goes wrong in the registry.
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    /// The socket path is over [`OPEN_SOCKET_PATH_MAX`] bytes.
    #[error(
        "the socket path {} is {len} bytes, over the {} byte limit for a socket path",
        .path.display(),
        OPEN_SOCKET_PATH_MAX
    )]
    PathTooLong {
        /// The socket path.
        path: PathBuf,
        /// Its length in bytes.
        len: usize,
    },
    /// A live server already listens on the socket.
    #[error("another session server already listens on {}", .0.display())]
    InUse(PathBuf),
    /// Any other I/O failure.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The server's answer to a hello failed.
    #[error(transparent)]
    Session(#[from] SessionError),
    /// A started server did not start; its message.
    #[error("the session server did not start: {0}")]
    Start(String),
}

/// A live session server, as a listing found it.
#[derive(Clone, Debug)]
pub struct Found {
    /// Its socket.
    pub socket: PathBuf,
    /// Its answer to a hello.
    pub hello: HelloReply,
    /// When a client last attached to it: its socket's modification time.
    pub used: SystemTime,
}

/// The session [`open_dir`] found or started for a directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    /// The session.
    pub session: SessionId,
    /// Whether it is new: no server ran and no saved session was started, so it restored
    /// nothing.
    pub fresh: bool,
}

/// The directory of the session servers' sockets under `state_dir`.
#[must_use]
pub fn sessions_dir(state_dir: &Path) -> PathBuf {
    state_dir.join(SESSIONS_DIR)
}

/// The name of `session`'s socket: the first [`SOCKET_NAME_LEN`] lowercase hex digits of its
/// ID's 32-digit form.
#[must_use]
pub fn socket_name(session: SessionId) -> String {
    let mut digits = session.to_string().replace('-', "").to_ascii_lowercase();
    digits.truncate(SOCKET_NAME_LEN);
    digits
}

/// Whether `name` is a socket's, as [`socket_name`] makes it.
fn is_socket_name(name: &OsStr) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == SOCKET_NAME_LEN
        && bytes
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}

/// `session`'s socket under `state_dir`, measured as given, so a relative `state_dir` is allowed.
/// A path over [`OPEN_SOCKET_PATH_MAX`] bytes is [`RegistryError::PathTooLong`].
///
/// # Errors
///
/// [`RegistryError::PathTooLong`].
pub fn socket_path(state_dir: &Path, session: SessionId) -> Result<PathBuf, RegistryError> {
    let path = sessions_dir(state_dir).join(socket_name(session));
    let len = path.as_os_str().len();
    if len > OPEN_SOCKET_PATH_MAX {
        return Err(RegistryError::PathTooLong { path, len });
    }
    Ok(path)
}

/// `session`'s server's log, beside its socket.
#[must_use]
pub fn log_path(state_dir: &Path, session: SessionId) -> PathBuf {
    sessions_dir(state_dir).join(format!("{}{LOG_SUFFIX}", socket_name(session)))
}

/// Opens `session`'s server's log for appending, creating [`sessions_dir`] private and the log
/// with mode `0600`.
///
/// # Errors
///
/// When the directory or the file cannot be created or opened.
pub fn open_log(state_dir: &Path, session: SessionId) -> io::Result<File> {
    ensure_private_dir(&sessions_dir(state_dir))?;
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(PRIVATE_FILE_MODE)
        .open(log_path(state_dir, session))
}

/// A connection to `session`'s server.
///
/// # Errors
///
/// [`RegistryError::PathTooLong`], or [`RegistryError::Io`] when the connect fails.
pub fn connect(state_dir: &Path, session: SessionId) -> Result<UnixStream, RegistryError> {
    let path = socket_path(state_dir, session)?;
    Ok(UnixStream::connect(path)?)
}

/// Every live session server under `state_dir`, each identified with a hello that attaches
/// nothing.
///
/// Every entry of [`sessions_dir`] named like a socket is probed. A stale socket is removed; a
/// connect or identify error, or a file that is not a socket, skips the entry and leaves it.
///
/// A server whose session is ending can leave the listing, since it no longer answers the hello,
/// while its socket still takes a connect, which [`running`] reads.
#[must_use]
pub fn list(state_dir: &Path) -> Vec<Found> {
    let Ok(entries) = fs::read_dir(sessions_dir(state_dir)) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| is_socket_name(&entry.file_name()))
        .filter_map(|entry| identify_at(&entry.path()))
        .collect()
}

/// The server listening on `socket`, identified; `None` when nothing live answers there.
fn identify_at(socket: &Path) -> Option<Found> {
    let Probe::Live(stream) = probe(socket) else {
        return None;
    };
    let used = fs::symlink_metadata(socket)
        .and_then(|m| m.modified())
        .ok()?;
    stream.set_read_timeout(Some(IDENTIFY_TIMEOUT)).ok()?;
    match identify(stream) {
        Ok(hello) => Some(Found {
            socket: socket.to_path_buf(),
            hello,
            used,
        }),
        Err(e) => {
            tracing::debug!(
                "the session server at {} did not answer: {e}",
                socket.display()
            );
            None
        }
    }
}

/// `dir`'s session under `state_dir`: of the servers whose hello names `dir`, canonical, the one
/// a client attached to last.
#[must_use]
pub fn find(state_dir: &Path, dir: &Path) -> Option<Found> {
    let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    list(state_dir)
        .into_iter()
        .filter(|found| Path::new(&found.hello.dir) == dir)
        .max_by_key(|found| found.used)
}

/// `dir`'s session under `state_dir`, or, when it has none, the session `start` starts, found
/// under an exclusive lock on `dir`'s lock file, so that callers racing for one directory start
/// one server between them.
///
/// # Errors
///
/// [`RegistryError::Io`] when the lock cannot be taken or `start` fails, and any error of
/// connecting to and identifying the session `start` returned.
pub fn find_or_create(
    state_dir: &Path,
    dir: &Path,
    start: impl FnOnce() -> io::Result<SessionId>,
) -> Result<Found, RegistryError> {
    let (_held, canonical) = lock_dir(state_dir, dir)?;
    if let Some(found) = find(state_dir, &canonical) {
        return Ok(found);
    }
    let session = start()?;
    let socket = socket_path(state_dir, session)?;
    let stream = UnixStream::connect(&socket)?;
    let used = fs::symlink_metadata(&socket)?.modified()?;
    stream.set_read_timeout(Some(IDENTIFY_TIMEOUT))?;
    let hello = identify(stream)?;
    Ok(Found {
        socket,
        hello,
        used,
    })
}

/// Open Folder's session for `dir` under `state_dir` (`specs/sessions.md#the-registry`): its
/// running session a client attached to last, else its saved session saved last, started under
/// its ID with `wolf`, else a new session started with `wolf`, which is [`Opened::fresh`]. Found
/// under `dir`'s lock, as [`find_or_create`] finds.
///
/// # Errors
///
/// Those of [`find_or_create`], a start's error among them.
pub fn open_dir(state_dir: &Path, wolf: &Path, dir: &Path) -> Result<Opened, RegistryError> {
    let mut fresh = false;
    let found = find_or_create(state_dir, dir, || {
        let saved = saved_session(state_dir, dir);
        fresh = saved.is_none();
        start_server(wolf, dir, saved).map_err(io::Error::other)
    })?;
    Ok(Opened {
        session: found.hello.session,
        fresh,
    })
}

/// `dir`'s saved session under `state_dir`: of the `session_state` rows whose directory is `dir`,
/// canonical, the one saved last.
fn saved_session(state_dir: &Path, dir: &Path) -> Option<SessionId> {
    let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    SessionStore::open(state_dir)
        .sessions()
        .into_iter()
        .find(|(_, directory)| Path::new(directory) == dir)
        .map(|(session, _)| session)
}

/// Whether `session`'s socket under `state_dir` takes a connect, which a server that has answered
/// `end` can still do until it exits. A stale socket is removed, as a listing removes it.
#[must_use]
pub fn running(state_dir: &Path, session: SessionId) -> bool {
    socket_path(state_dir, session).is_ok_and(|socket| matches!(probe(&socket), Probe::Live(_)))
}

/// Starts `session`'s server in `dir` with `wolf` when none answers on its socket, under `dir`'s
/// lock, as [`find_or_create`] takes it. `true` when it started one, which restores the
/// session's saved tab.
///
/// # Errors
///
/// [`RegistryError::Io`] when the lock cannot be taken, and a start's error.
pub fn ensure(
    state_dir: &Path,
    wolf: &Path,
    session: SessionId,
    dir: &Path,
) -> Result<bool, RegistryError> {
    let _held = lock_dir(state_dir, dir)?;
    if running(state_dir, session) {
        return Ok(false);
    }
    start_server(wolf, dir, Some(session))?;
    Ok(true)
}

/// Ends `session` under `state_dir` and starts it again under its ID with `wolf`, keeping its
/// saved tab (`specs/sessions.md#versions`), as for a server of another protocol version.
///
/// `end` deletes the session's `session_state` row, so the row is read first, the session is
/// ended through an [`Unattached`] connection, whose `end` a server of any version answers, and
/// once no server answers on its socket the row is written back and [`ensure`] starts the session
/// in the directory its server's hello named, restoring the tab with fresh shells. An `end`
/// refused without `force` is returned as is, and a session no server runs is started from its
/// row.
///
/// Front-ends reach it through [`Host::restart`](crate::session::attach::Host::restart).
///
/// # Errors
///
/// [`RegistryError::Io`] of kind [`io::ErrorKind::NotFound`] when no server runs the session and
/// it has no row, [`RegistryError::InUse`] when its server still answers [`RESTART_WAIT`] after it
/// ended, and those of [`Unattached::connect`], its `end` and [`ensure`].
pub fn restart(
    state_dir: &Path,
    wolf: &Path,
    session: SessionId,
    force: bool,
) -> Result<EndReply, RegistryError> {
    let store = SessionStore::open(state_dir);
    let saved = store.read(session);
    let Some(unattached) = Unattached::connect(state_dir, session)? else {
        let saved = saved.ok_or_else(|| not_found(session))?;
        ensure(state_dir, wolf, session, Path::new(&saved.directory))?;
        return Ok(EndReply {
            ended: true,
            ..EndReply::default()
        });
    };
    let dir = unattached.hello().dir.clone();
    let reply = unattached.end(force)?;
    if !reply.ended {
        return Ok(reply);
    }
    wait_gone(state_dir, session)?;
    if let Some(saved) = &saved {
        store.write(session, &saved.directory, &saved.tab);
    }
    ensure(state_dir, wolf, session, Path::new(&dir))?;
    Ok(reply)
}

/// The error of a session no server runs and no row holds.
fn not_found(session: SessionId) -> RegistryError {
    RegistryError::Io(io::Error::new(
        io::ErrorKind::NotFound,
        format!("no session {session} is running or saved"),
    ))
}

/// Waits until no server answers on `session`'s socket under `state_dir`, probing every
/// [`RESTART_POLL`] for up to [`RESTART_WAIT`].
fn wait_gone(state_dir: &Path, session: SessionId) -> Result<(), RegistryError> {
    let deadline = Instant::now() + RESTART_WAIT;
    while running(state_dir, session) {
        if Instant::now() >= deadline {
            return Err(RegistryError::InUse(socket_path(state_dir, session)?));
        }
        std::thread::sleep(RESTART_POLL);
    }
    Ok(())
}

/// Takes `dir`'s find-or-create lock under `state_dir`, creating [`sessions_dir`] private, and
/// returns it with `dir`'s canonical path. The lock is held until the file is dropped.
fn lock_dir(state_dir: &Path, dir: &Path) -> Result<(File, PathBuf), RegistryError> {
    let sessions = sessions_dir(state_dir);
    ensure_private_dir(&sessions)?;
    let canonical = fs::canonicalize(dir)?;
    let lock_path = sessions.join(format!("{}{LOCK_SUFFIX}", swap_dir_name(&canonical)));
    Ok((lock_exclusive(&lock_path)?, canonical))
}

/// Opens `path`, creating it with mode `0600`, and takes an exclusive `flock` on it, blocking.
/// The lock is held until the file is dropped.
fn lock_exclusive(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(PRIVATE_FILE_MODE)
        .open(path)?;
    loop {
        // SAFETY: the descriptor is the open file's, which outlives the call.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
        if rc == 0 {
            return Ok(file);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// Starts a detached session server, `wolf internal-server --dir <dir> [--session <session>]`
/// run from `wolf`, and returns its session once it listens. The server takes its state
/// directory from this process's environment, with the launch record undone, as a terminal's
/// shell takes it, so it finds its runtime beside its own binary.
///
/// # Errors
///
/// [`RegistryError::Io`] when `wolf` cannot be run, and [`RegistryError::Start`] with its stderr
/// when it exits non-zero or prints no session ID.
pub fn start_server(
    wolf: &Path,
    dir: &Path,
    session: Option<SessionId>,
) -> Result<SessionId, RegistryError> {
    let mut cmd = Command::new(wolf);
    for (name, prior) in launch_env_undo() {
        match prior {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        };
    }
    cmd.arg("internal-server").arg("--dir").arg(dir);
    if let Some(session) = session {
        cmd.arg("--session").arg(session.to_string());
    }
    let out = cmd.stdin(Stdio::null()).output()?;
    if !out.status.success() {
        return Err(RegistryError::Start(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout.lines().next().unwrap_or_default();
    SessionId::parse(line.trim()).ok_or_else(|| {
        RegistryError::Start(format!(
            "it printed {line:?}, not a session ID; its stderr reads: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    })
}

/// Sets `socket`'s modification time to now, by which [`find`] orders a directory's sessions.
pub(crate) fn touch(socket: &Path) {
    let Ok(path) = CString::new(socket.as_os_str().as_bytes()) else {
        return;
    };
    // SAFETY: `path` is NUL-terminated, and a null `times` means now.
    let rc = unsafe { libc::utimes(path.as_ptr(), std::ptr::null()) };
    if rc != 0 {
        tracing::debug!(
            "could not touch the session socket {}: {}",
            socket.display(),
            io::Error::last_os_error()
        );
    }
}

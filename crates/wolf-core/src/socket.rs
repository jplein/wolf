//! The private Unix sockets core listens on: the open channel's and each session server's.
//!
//! [`bind_private`] binds a socket inside a directory no other user can enter, replacing a stale
//! one and refusing a live one, by [`probe`]'s rule. [`accept_until_stopped`] is the accept loop
//! both listeners run.
//!
//! A socket bound and not yet listening refuses a connect, as a stale one does. So
//! [`bind_private`] holds [`lock_socket_dir`] on its directory from its probe until its socket
//! listens, and [`probe`] takes that lock and connects again before it removes a refused socket.

use std::fs::{self, File, Permissions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::state::ensure_private_dir;

/// What a socket path holds, as [`probe`] finds it.
pub(crate) enum Probe {
    /// Nothing is there.
    Absent,
    /// A live listener accepted the connection, which is handed back.
    Live(UnixStream),
    /// A socket whose connect is refused under its directory's lock: stale, and removed.
    Stale,
    /// Any other connect failure, a file there that is not a socket, or a failure to lock its
    /// directory. Nothing is removed.
    Other(io::Error),
}

/// Connects to `path` to learn what holds it, and removes a stale socket.
///
/// A refused connect is tried again under [`lock_socket_dir`] on `path`'s directory, which
/// [`bind_private`] holds until its socket listens, so a socket still being bound is never taken
/// for stale.
pub(crate) fn probe(path: &Path) -> Probe {
    probe_in(path, false)
}

/// [`probe`], where `locked` says whether the caller holds [`lock_socket_dir`] on `path`'s
/// directory, under which a refused socket is stale.
fn probe_in(path: &Path, locked: bool) -> Probe {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Probe::Absent;
    };
    match UnixStream::connect(path) {
        Ok(stream) => Probe::Live(stream),
        Err(e) if e.kind() == io::ErrorKind::ConnectionRefused && meta.file_type().is_socket() => {
            if !locked {
                let dir = path.parent().filter(|dir| !dir.as_os_str().is_empty());
                return match lock_socket_dir(dir.unwrap_or(Path::new("."))) {
                    Ok(_held) => probe_in(path, true),
                    Err(e) => Probe::Other(e),
                };
            }
            let removed = fs::remove_file(path);
            match removed {
                Ok(()) => Probe::Stale,
                Err(e) if e.kind() == io::ErrorKind::NotFound => Probe::Stale,
                Err(e) => Probe::Other(e),
            }
        }
        Err(e) => Probe::Other(e),
    }
}

/// Opens `dir` and takes an exclusive `flock` on it, blocking. The lock is held until the file is
/// dropped.
fn lock_socket_dir(dir: &Path) -> io::Result<File> {
    let file = File::open(dir)?;
    loop {
        // SAFETY: the descriptor is the open file's, which outlives the call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(file);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// Why [`bind_private`] did not bind.
#[derive(Debug)]
pub(crate) enum BindError {
    /// A live listener holds the socket.
    InUse,
    /// The directory could not be made private, the probe failed, or the bind did.
    Io(io::Error),
}

impl From<io::Error> for BindError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// A bound, non-blocking listener. Dropping it removes its socket file, unless another listener
/// has replaced that file since.
pub(crate) struct BoundSocket {
    /// The listener.
    pub(crate) listener: UnixListener,
    /// The socket file's `(dev, ino)`.
    file: (u64, u64),
    /// The socket's absolute path, so a later change of directory unlinks the right file.
    path: PathBuf,
}

impl Drop for BoundSocket {
    fn drop(&mut self) {
        let (dev, ino) = self.file;
        let ours = fs::symlink_metadata(&self.path).is_ok_and(|m| m.dev() == dev && m.ino() == ino);
        if ours {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Binds `socket`, an entry of `dir`, with mode `0600`, non-blocking.
///
/// It first creates `dir` with mode `0700`, or narrows an existing one to it, and refuses a
/// directory it cannot make private. A stale socket at the path is replaced, and a live one is
/// [`BindError::InUse`]. Any other connect failure, or a file at the path that is not a socket,
/// is [`BindError::Io`]; neither removes the file.
///
/// It holds [`lock_socket_dir`] on `dir` from its probe until the socket listens, so no
/// [`probe`] takes the socket for stale in between.
pub(crate) fn bind_private(dir: &Path, socket: &Path) -> Result<BoundSocket, BindError> {
    // Bound only inside a directory no other user can enter, so no chmod window exposes it.
    ensure_private_dir(dir)?;
    if fs::metadata(dir)?.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the socket's directory cannot be made private",
        )
        .into());
    }
    let _held = lock_socket_dir(dir)?;
    match probe_in(socket, true) {
        Probe::Absent | Probe::Stale => {}
        Probe::Live(_) => return Err(BindError::InUse),
        Probe::Other(e) => return Err(BindError::Io(e)),
    }
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(socket, Permissions::from_mode(0o600))?;
    let meta = fs::metadata(socket)?;
    let path = std::path::absolute(socket)?;
    listener.set_nonblocking(true)?;
    Ok(BoundSocket {
        listener,
        file: (meta.dev(), meta.ino()),
        path,
    })
}

/// Accepts connections on `listener` until `stopped` reads end of file, handing each to
/// `on_accept` blocking. After a failed accept it waits `backoff` before accepting again, still
/// stopping at once. `what` names the listener in its log lines.
pub(crate) fn accept_until_stopped(
    listener: &UnixListener,
    stopped: &UnixStream,
    backoff: Duration,
    what: &str,
    mut on_accept: impl FnMut(UnixStream),
) {
    let mut fds = [
        libc::pollfd {
            fd: listener.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: stopped.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    loop {
        // SAFETY: `fds` is valid for its two entries, whose descriptors outlive the call.
        let rc = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
        if rc < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            tracing::warn!("{what}: poll failed, the listener stops");
            return;
        }
        if fds[1].revents != 0 {
            return;
        }
        match listener.accept() {
            // An accepted socket inherits the listener's O_NONBLOCK on macOS.
            Ok((stream, _)) => match stream.set_nonblocking(false) {
                Ok(()) => on_accept(stream),
                Err(e) => tracing::warn!("{what}: an accepted connection stays non-blocking: {e}"),
            },
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => {
                tracing::warn!("{what}: accept failed: {e}");
                if stop_requested(stopped, backoff) {
                    return;
                }
            }
        }
    }
}

/// Whether `stopped` reports anything, end of file as [`accept_until_stopped`] reads it, within
/// `wait`. An interrupted or failed poll counts as not stopped.
fn stop_requested(stopped: &UnixStream, wait: Duration) -> bool {
    let mut fd = libc::pollfd {
        fd: stopped.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let timeout = libc::c_int::try_from(wait.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: `fd` is one valid entry whose descriptor outlives the call.
    let rc = unsafe { libc::poll(&mut fd, 1, timeout) };
    rc > 0 && fd.revents != 0
}

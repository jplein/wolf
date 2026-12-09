//! The channel the `wolf` command reaches a running Wolf through, as
//! `specs/cli-and-file-open.md#2-the-channel` specifies: a Unix-domain socket in
//! [`crate::state_dir`] carrying one JSON request line, which names its command, and its JSON
//! reply lines.
//!
//! [`OpenClient`] is the command's side. [`OpenListener`] is the app's: one per process, on
//! std threads rather than a core's runtime, since every core belongs to a tab that can close.
//! It queues each `open-file` request it takes and calls its [`WakeFn`], and the front-end drains
//! the queue on the wake, as it drains [`crate::WolfCore::drain_commands`]. A wait drains holding
//! its connection as an [`OpenWait`], which answers the command when the wait ends.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, Permissions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::file_open::OpenTarget;
use crate::ids::TabId;
use crate::shared::WakeFn;

/// The socket's file name inside the state directory.
pub const OPEN_SOCKET_NAME: &str = "wolf.sock";

/// The longest socket path in bytes, on both platforms: macOS's `sun_path` holds 104 bytes,
/// the terminating NUL included.
pub const OPEN_SOCKET_PATH_MAX: usize = 103;

/// How long the listener waits for a connection's request line before refusing it.
pub const OPEN_REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

/// The longest request line the listener reads, newline included.
pub const OPEN_REQUEST_MAX: u64 = 64 * 1024;

/// The `command` of the request [`OpenClient::send`] writes and the listener carries out.
const OPEN_FILE_COMMAND: &str = "open-file";

/// How often [`OpenClient::connect_or_launch`] retries while a launched app starts.
const LAUNCH_RETRY_INTERVAL: Duration = Duration::from_millis(50);

/// How long the open listener's accept loop waits after a failed accept before it accepts
/// again. On Linux a full descriptor table leaves the connection queued and the listener
/// readable, so an immediate retry spins.
/// See notes/crates-wolf-core-src-decisions.md#the-descriptor-limit
pub const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);

/// What goes wrong on either side of the channel.
#[derive(Debug, thiserror::Error)]
pub enum OpenChannelError {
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
    /// Nothing listens on the socket: no file there, or a stale one.
    #[error("Wolf is not running: nothing listens on {}", .0.display())]
    NotListening(PathBuf),
    /// A live listener already has the socket.
    #[error("another Wolf already listens on {}", .0.display())]
    InUse(PathBuf),
    /// The launch hook failed.
    #[error("could not launch Wolf: {0}")]
    Launch(io::Error),
    /// A reply line that is not an [`OpenReply`].
    #[error("Wolf sent a malformed reply: {0}")]
    Protocol(String),
    /// Any other I/O failure, a read timeout included.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// The socket path inside `state_dir`, measured as given, so a relative `state_dir` is
/// allowed. A path over [`OPEN_SOCKET_PATH_MAX`] bytes is [`OpenChannelError::PathTooLong`].
pub fn open_socket_path(state_dir: &Path) -> Result<PathBuf, OpenChannelError> {
    let path = state_dir.join(OPEN_SOCKET_NAME);
    let len = path.as_os_str().len();
    if len > OPEN_SOCKET_PATH_MAX {
        return Err(OpenChannelError::PathTooLong { path, len });
    }
    Ok(path)
}

/// The fields of an `open-file` request, which the request line carries beside its `command`.
/// Each field defaults when absent, and unknown keys are ignored, so either side can gain a field.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenRequest {
    /// The absolute path to open, unresolved; `None` to launch or activate Wolf.
    pub path: Option<PathBuf>,
    /// Whether the command waits for the opened buffer to close.
    pub wait: bool,
    /// The command's `WOLF_TAB_ID`, when set and well-formed.
    pub tab_id: Option<TabId>,
}

impl OpenRequest {
    /// What the request's path names, decided on the app's side.
    #[must_use]
    pub fn target(&self) -> OpenTarget {
        OpenTarget::of(self.path.as_deref())
    }
}

/// The code of a failure: the `code` of the channel's error reply, and the `code` of the `wolf`
/// command's JSON `error`. `specs/wolf-command.md#5-exit-statuses-and-error-codes` gives the exit
/// status each ends the command with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    /// The command line breaks the grammar, or gives `--host`. The command's own.
    Usage,
    /// The command, or the request's `command`, is not carried out.
    NotImplemented,
    /// Wolf cannot be reached, or does not answer as the channel specifies. The command's own.
    Unreachable,
    /// The request breaks the channel's rules. The listener's.
    BadRequest,
    /// A wait ended any way but its buffer closing. The command's own.
    WaitFailed,
}

/// A reply line, tagged by `"reply"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum OpenReply {
    /// The app has the request.
    Taken,
    /// A wait ended; `status` is the command's exit status.
    WaitEnded {
        /// `0` for a closed buffer, anything else for another end.
        status: i32,
    },
    /// The request failed, and the command exits with the status `code` gives.
    Error {
        /// What failed.
        code: ErrorCode,
        /// Why, for the command's stderr or its JSON `error`.
        message: String,
    },
}

/// The command's end of one connection.
pub struct OpenClient {
    reader: BufReader<UnixStream>,
}

impl OpenClient {
    /// Connects to the listener in `state_dir`. No socket file, or a stale one, is
    /// [`OpenChannelError::NotListening`].
    pub fn connect(state_dir: &Path) -> Result<OpenClient, OpenChannelError> {
        let path = open_socket_path(state_dir)?;
        match UnixStream::connect(&path) {
            Ok(stream) => Ok(OpenClient {
                reader: BufReader::new(stream),
            }),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                Err(OpenChannelError::NotListening(path))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Connects, and when nothing listens, calls `launch` once and retries until a listener
    /// answers or `timeout` passes. A failing `launch` is returned at once as
    /// [`OpenChannelError::Launch`].
    pub fn connect_or_launch(
        state_dir: &Path,
        launch: impl FnOnce() -> io::Result<()>,
        timeout: Duration,
    ) -> Result<OpenClient, OpenChannelError> {
        match OpenClient::connect(state_dir) {
            Err(OpenChannelError::NotListening(_)) => {}
            other => return other,
        }
        launch().map_err(OpenChannelError::Launch)?;
        let deadline = Instant::now() + timeout;
        loop {
            match OpenClient::connect(state_dir) {
                Err(OpenChannelError::NotListening(path)) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return Err(OpenChannelError::NotListening(path));
                    }
                    thread::sleep(LAUNCH_RETRY_INTERVAL.min(deadline - now));
                }
                other => return other,
            }
        }
    }

    /// Sends `request` as one `open-file` request line.
    pub fn send(&mut self, request: &OpenRequest) -> Result<(), OpenChannelError> {
        let line = OpenFileLine {
            command: OPEN_FILE_COMMAND,
            request,
        };
        let mut line = serde_json::to_vec(&line).map_err(io::Error::other)?;
        line.push(b'\n');
        self.reader.get_mut().write_all(&line)?;
        Ok(())
    }

    /// The next reply, or `None` once the app closes the connection.
    pub fn read_reply(&mut self) -> Result<Option<OpenReply>, OpenChannelError> {
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        serde_json::from_str(&line)
            .map(Some)
            .map_err(|e| OpenChannelError::Protocol(format!("{e}: {line:?}")))
    }

    /// Bounds each [`read_reply`](Self::read_reply); `None` waits indefinitely.
    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> Result<(), OpenChannelError> {
        self.reader.get_ref().set_read_timeout(timeout)?;
        Ok(())
    }
}

/// The line [`OpenClient::send`] writes: the request's fields beside its `command`.
#[derive(Serialize)]
struct OpenFileLine<'a> {
    command: &'static str,
    #[serde(flatten)]
    request: &'a OpenRequest,
}

/// The app's end of a `wolf --wait` connection, which answers the command once with how the
/// wait ended.
///
/// Dropping an unended wait answers `1`, so a wait lost with its tab, its core or the app ends
/// the command rather than leaving it hanging. Write errors are ignored: a command that has gone
/// needs no answer.
pub struct OpenWait {
    stream: Option<UnixStream>,
}

impl OpenWait {
    /// Answers the command with [`OpenReply::WaitEnded`] carrying `status`, then closes.
    pub fn end(mut self, status: i32) {
        self.finish(status);
    }

    /// Whether the command still holds its end of the connection. It never blocks.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        let Some(stream) = &self.stream else {
            return false;
        };
        let mut fd = libc::pollfd {
            fd: stream.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `fd` is one valid entry whose descriptor outlives the call.
        let rc = unsafe { libc::poll(&mut fd, 1, 0) };
        // Nothing to read, or a failed poll: no sign of a hang-up.
        if rc <= 0 {
            return true;
        }
        if fd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            return false;
        }
        let mut byte = 0u8;
        // SAFETY: `byte` is valid for the one byte asked for; the peek consumes nothing.
        let read = unsafe {
            libc::recv(
                stream.as_raw_fd(),
                std::ptr::addr_of_mut!(byte).cast(),
                1,
                libc::MSG_PEEK | libc::MSG_DONTWAIT,
            )
        };
        read != 0
    }

    fn finish(&mut self, status: i32) {
        if let Some(mut stream) = self.stream.take() {
            write_reply(&mut stream, &OpenReply::WaitEnded { status });
        }
    }
}

impl Drop for OpenWait {
    fn drop(&mut self) {
        self.finish(1);
    }
}

impl std::fmt::Debug for OpenWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenWait")
            .field("ended", &self.stream.is_none())
            .finish()
    }
}

/// A request the listener took, with its [`OpenWait`] when the request waits.
#[derive(Debug)]
pub struct TakenRequest {
    /// The request as the command sent it.
    pub request: OpenRequest,
    /// The connection to answer when the wait ends; `None` for a request that does not wait.
    pub wait: Option<OpenWait>,
}

/// The waits a core holds, keyed by the id its Neovim reports them by.
///
/// Each method removes under the lock and ends or drops after releasing it, so no reply is
/// written with the lock held.
#[derive(Clone, Default)]
pub(crate) struct WaitRegistry {
    inner: Arc<Mutex<WaitTable>>,
}

#[derive(Default)]
struct WaitTable {
    next: u64,
    waits: HashMap<u64, OpenWait>,
}

impl WaitRegistry {
    /// Holds `wait` and returns its id; ids start at 1 in each registry.
    pub(crate) fn insert(&self, wait: OpenWait) -> u64 {
        let mut table = self.inner.lock();
        table.next += 1;
        let id = table.next;
        table.waits.insert(id, wait);
        id
    }

    /// Ends wait `id` with `status`; an unknown id is a no-op.
    pub(crate) fn end(&self, id: u64, status: i32) {
        let wait = self.inner.lock().waits.remove(&id);
        if let Some(wait) = wait {
            wait.end(status);
        }
    }

    /// The ids among `ids` this registry holds whose command is still connected. A held wait
    /// whose command hung up is dropped.
    pub(crate) fn live(&self, ids: &[u64]) -> Vec<u64> {
        let mut live = Vec::new();
        let mut gone = Vec::new();
        {
            let mut table = self.inner.lock();
            for id in ids {
                match table.waits.get(id) {
                    Some(wait) if wait.is_connected() => live.push(*id),
                    Some(_) => gone.extend(table.waits.remove(id)),
                    None => {}
                }
            }
        }
        drop(gone);
        live
    }

    /// Drops every held wait, so each answers `1`.
    pub(crate) fn end_all(&self) {
        let waits: Vec<OpenWait> = self.inner.lock().waits.drain().map(|(_, w)| w).collect();
        drop(waits);
    }
}

/// What the listener's threads share with it.
struct Shared {
    queue: Mutex<VecDeque<TakenRequest>>,
    wake: WakeFn,
}

/// The app's end: a listening socket whose taken requests a front-end drains on a wake.
///
/// Each connection is served on a thread of its own, so a client that stalls holds up no
/// other. A plain request is queued before its `Taken` reply. A wait is answered `Taken` first
/// and queued after, so its final reply can never precede `Taken`; a drain right after a wait's
/// `Taken` may miss it until the next wake. A request it does not carry out is answered
/// [`OpenReply::Error`] and never queued. Dropping the listener stops it and removes its socket
/// file, unless another listener has replaced that file since.
pub struct OpenListener {
    shared: Arc<Shared>,
    socket: PathBuf,
    /// The socket file's `(dev, ino)` and absolute path, for the unlink on drop.
    file: ((u64, u64), PathBuf),
    /// Dropping it wakes the accept thread to stop.
    stop: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
}

impl OpenListener {
    /// Listens on the socket in `state_dir`, and calls `wake` after queueing each request.
    ///
    /// `bind` creates `state_dir` with mode `0700`, or narrows an existing one to it, before it
    /// binds, and refuses a directory it cannot make private with [`OpenChannelError::Io`].
    ///
    /// A socket whose connect is refused is stale, and is replaced. A live listener's socket is
    /// [`OpenChannelError::InUse`]. Any other connect failure, or a file at the path that is not
    /// a socket, is [`OpenChannelError::Io`]; neither removes the file.
    ///
    /// `bind` ignores `SIGPIPE` for the whole process, as [`crate::WolfCore::start`] does, since
    /// a reply can go to a command that has gone before any core started.
    pub fn bind(state_dir: &Path, wake: WakeFn) -> Result<OpenListener, OpenChannelError> {
        // SAFETY: setting a disposition to `SIG_IGN` installs no handler.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
        let socket = open_socket_path(state_dir)?;
        // Bound only inside a directory no other user can enter, so no chmod window exposes it.
        crate::state::ensure_private_dir(state_dir)?;
        if fs::metadata(state_dir)?.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the state directory cannot be made private",
            )
            .into());
        }
        if let Ok(meta) = fs::symlink_metadata(&socket) {
            match UnixStream::connect(&socket) {
                Ok(_) => return Err(OpenChannelError::InUse(socket)),
                Err(e)
                    if e.kind() == io::ErrorKind::ConnectionRefused
                        && meta.file_type().is_socket() =>
                {
                    fs::remove_file(&socket)?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        let listener = UnixListener::bind(&socket)?;
        fs::set_permissions(&socket, Permissions::from_mode(0o600))?;
        let meta = fs::metadata(&socket)?;
        let file = ((meta.dev(), meta.ino()), std::path::absolute(&socket)?);
        listener.set_nonblocking(true)?;
        let (stop, stopped) = UnixStream::pair()?;
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            wake,
        });
        let accept_shared = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("wolf-open-listen".to_owned())
            .spawn(move || accept_loop(&listener, &stopped, &accept_shared))?;
        Ok(OpenListener {
            shared,
            socket,
            file,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// The requests taken since the last drain, in arrival order, each with its wait.
    #[must_use]
    pub fn drain_taken(&self) -> Vec<TakenRequest> {
        self.shared.queue.lock().drain(..).collect()
    }

    /// The requests taken since the last drain, in arrival order. Every wait among them is
    /// dropped, so each of those commands is answered `1`.
    #[must_use]
    pub fn drain_requests(&self) -> Vec<OpenRequest> {
        self.drain_taken()
            .into_iter()
            .map(|taken| taken.request)
            .collect()
    }

    /// The socket path, as [`open_socket_path`] made it.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket
    }
}

impl Drop for OpenListener {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let ((dev, ino), path) = &self.file;
        let ours = fs::symlink_metadata(path).is_ok_and(|m| m.dev() == *dev && m.ino() == *ino);
        if ours {
            let _ = fs::remove_file(path);
        }
    }
}

/// Accepts connections until `stopped` reads end of file, serving each on its own thread. After a
/// failed accept it waits [`ACCEPT_BACKOFF`] before accepting again, still stopping at once when
/// the listener is dropped.
fn accept_loop(listener: &UnixListener, stopped: &UnixStream, shared: &Arc<Shared>) {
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
            tracing::warn!("open channel: poll failed, the listener stops");
            return;
        }
        if fds[1].revents != 0 {
            return;
        }
        match listener.accept() {
            Ok((stream, _)) => {
                let shared = Arc::clone(shared);
                let spawned = thread::Builder::new()
                    .name("wolf-open-conn".to_owned())
                    .spawn(move || serve(stream, &shared));
                if let Err(e) = spawned {
                    tracing::warn!("open channel: cannot serve a connection: {e}");
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => {
                tracing::warn!("open channel: accept failed: {e}");
                if stop_requested(stopped, ACCEPT_BACKOFF) {
                    return;
                }
            }
        }
    }
}

/// Whether `stopped` reports anything, end of file as [`accept_loop`] reads it, within `wait`.
/// An interrupted or failed poll counts as not stopped.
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

/// Reads one request from `stream`, queues and wakes for one it takes, and replies.
fn serve(mut stream: UnixStream, shared: &Shared) {
    // An accepted socket inherits the listener's O_NONBLOCK on macOS.
    let ready = stream
        .set_nonblocking(false)
        .and_then(|()| stream.set_read_timeout(Some(OPEN_REQUEST_TIMEOUT)));
    if ready.is_err() {
        return;
    }
    match read_request(&stream) {
        Ok(request) if request.wait => {
            write_reply(&mut stream, &OpenReply::Taken);
            let wait = OpenWait {
                stream: Some(stream),
            };
            push(shared, request, Some(wait));
        }
        Ok(request) => {
            push(shared, request, None);
            write_reply(&mut stream, &OpenReply::Taken);
        }
        Err((code, message)) => write_reply(&mut stream, &OpenReply::Error { code, message }),
    }
}

/// Queues `request` with `wait`, then wakes the front-end.
fn push(shared: &Shared, request: OpenRequest, wait: Option<OpenWait>) {
    shared
        .queue
        .lock()
        .push_back(TakenRequest { request, wait });
    (shared.wake)();
}

/// Writes `reply` as one line, ignoring a failure: the command may have gone.
fn write_reply(stream: &mut UnixStream, reply: &OpenReply) {
    if let Ok(mut line) = serde_json::to_vec(reply) {
        line.push(b'\n');
        let _ = stream.write_all(&line);
    }
}

/// The request `stream` sends, or the error it is answered with.
fn read_request(stream: &UnixStream) -> Result<OpenRequest, (ErrorCode, String)> {
    let bad = |message: String| (ErrorCode::BadRequest, message);
    let mut line = Vec::new();
    BufReader::new(stream.take(OPEN_REQUEST_MAX))
        .read_until(b'\n', &mut line)
        .map_err(|e| {
            bad(format!(
                "no request arrived within {OPEN_REQUEST_TIMEOUT:?}: {e}"
            ))
        })?;
    if line.last() != Some(&b'\n') {
        return Err(bad(if line.len() as u64 >= OPEN_REQUEST_MAX {
            format!("the request is over {OPEN_REQUEST_MAX} bytes")
        } else {
            "the request ended without a newline".to_owned()
        }));
    }
    let object: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(&line).map_err(|e| bad(format!("malformed request: {e}")))?;
    match object.get("command").and_then(serde_json::Value::as_str) {
        Some(OPEN_FILE_COMMAND) => {}
        Some(command) => {
            return Err((
                ErrorCode::NotImplemented,
                format!("Wolf does not carry out {command}"),
            ))
        }
        None => return Err(bad("the request names no command".to_owned())),
    }
    let request: OpenRequest = serde_json::from_value(serde_json::Value::Object(object))
        .map_err(|e| bad(format!("malformed request: {e}")))?;
    if request
        .path
        .as_deref()
        .is_some_and(|path| !path.is_absolute())
    {
        return Err(bad("the request's path is not absolute".to_owned()));
    }
    if request.wait && !matches!(request.target(), OpenTarget::File(_)) {
        return Err(bad("--wait needs a file".to_owned()));
    }
    Ok(request)
}

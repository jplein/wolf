//! The channel the `wolf` command reaches a running Wolf through, as
//! `specs/cli-and-file-open.md#2-the-channel` specifies: a Unix-domain socket in
//! [`crate::state_dir`] carrying one JSON request line, which names its command, and its JSON
//! reply lines.
//!
//! [`OpenClient`] is the command's side. [`OpenListener`] is the app's: one per process, on
//! std threads rather than a core's runtime, since every core belongs to a tab that can close.
//! It answers a `list-` or `get-` command itself, from the [`AppStateStore`] a front-end attaches
//! ([`answer_query`]). It queues each `open-file` request it takes, and each `new-`, `close-` or
//! `focus-` command for a front-end that takes them, and calls its [`WakeFn`], and the front-end
//! drains the queue on the wake, as it drains [`crate::WolfCore::drain_commands`]. A wait drains
//! holding its connection as an [`OpenWait`], which answers the command when the wait ends, and a
//! command as a [`TakenCommand`], which answers it when the front-end has carried it out.

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Read as _, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::app_state::OpenWindow;
use crate::app_state_store::AppStateStore;
use crate::file_open::OpenTarget;
use crate::ids::{SessionId, TabId, WindowId};
use crate::shared::WakeFn;
use crate::socket::{accept_until_stopped, bind_private, BindError, BoundSocket};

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

/// The key of the activation token a request line carries
/// (`specs/cli-and-file-open.md#2-the-channel`).
pub const ACTIVATION_TOKEN_KEY: &str = "activation_token";

/// How often [`OpenClient::connect_or_launch`] retries while a launched app starts.
const LAUNCH_RETRY_INTERVAL: Duration = Duration::from_millis(50);

/// How long an accept loop, the open listener's or a session server's, waits after a failed
/// accept before it accepts again. On Linux a full descriptor table leaves the connection queued and the listener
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
    /// The command's `WOLF_SESSION_ID`, when set and well-formed.
    pub session_id: Option<SessionId>,
    /// The machine `--host` names, by the name given to `ssh`, whose path `path` is; `None` for
    /// this machine's.
    pub machine: Option<String>,
    /// Whether `path` names a directory on `machine`, which that machine's broker told `wolf`;
    /// read only with a `machine`.
    pub directory: bool,
}

impl OpenRequest {
    /// What the request's path names: decided on the app's side for a path of this machine, and
    /// by [`directory`](Self::directory) for one of another machine, kept as given.
    #[must_use]
    pub fn target(&self) -> OpenTarget {
        match (&self.machine, &self.path) {
            (Some(_), Some(path)) if self.directory => OpenTarget::Directory(path.clone()),
            (Some(_), Some(path)) => OpenTarget::File(path.clone()),
            _ => OpenTarget::of(self.path.as_deref()),
        }
    }
}

/// The code of a failure: the `code` of the channel's error reply, and the `code` of the `wolf`
/// command's JSON `error`. `specs/wolf-command.md#5-exit-statuses-and-error-codes` gives the exit
/// status each ends the command with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    /// The command line breaks the grammar, or gives `--host` to a command that refuses it. The
    /// command's own.
    Usage,
    /// The request's `command` is not carried out.
    NotImplemented,
    /// Wolf cannot be reached, or does not answer as the channel specifies, or a session's server
    /// cannot be started or does not answer as its protocol specifies. The command's own.
    Unreachable,
    /// The request breaks the channel's rules. The listener's.
    BadRequest,
    /// A wait ended any way but its buffer closing. The command's own.
    WaitFailed,
    /// An `ID` names no window, tab or session.
    NotFound,
    /// A close or a `delete-session` was refused, or a new window or tab could not open.
    Refused,
}

/// A `list-` or `get-` command, which the listener answers itself. Serialized, it is the
/// request line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "kebab-case")]
pub enum WindowQuery {
    /// `list-windows`.
    ListWindows,
    /// `get-window`.
    GetWindow {
        /// The window asked about.
        window: WindowId,
    },
    /// `list-tabs`.
    ListTabs {
        /// The window whose tabs to list, or `None` for every window's.
        #[serde(default)]
        window: Option<WindowId>,
    },
    /// `get-tab`.
    GetTab {
        /// The tab asked about.
        tab: TabId,
    },
}

impl WindowQuery {
    /// The command's name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            WindowQuery::ListWindows => "list-windows",
            WindowQuery::GetWindow { .. } => "get-window",
            WindowQuery::ListTabs { .. } => "list-tabs",
            WindowQuery::GetTab { .. } => "get-tab",
        }
    }
}

/// A `new-`, `close-` or `focus-` command, which a front-end carries out. Serialized, it is the
/// request line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "kebab-case")]
pub enum WindowCommand {
    /// `new-window`: a window with one tab, empty unless `session` or `dir` names what it
    /// attaches.
    NewWindow {
        /// The session to attach the tab to.
        #[serde(default)]
        session: Option<SessionId>,
        /// The directory, absolute, to open the tab on as Open Folder does.
        #[serde(default)]
        dir: Option<PathBuf>,
        /// The machine of `session` or `dir`, by the name given to `ssh`; `None` for this one.
        #[serde(default)]
        machine: Option<String>,
    },
    /// `new-tab`: a tab, empty unless `session` or `dir` names what it attaches.
    NewTab {
        /// The window to open it in, or `None` for the most recently active one.
        #[serde(default)]
        window: Option<WindowId>,
        /// The session to attach the tab to.
        #[serde(default)]
        session: Option<SessionId>,
        /// The directory, absolute, to open the tab on as Open Folder does.
        #[serde(default)]
        dir: Option<PathBuf>,
        /// The machine of `session` or `dir`, by the name given to `ssh`; `None` for this one.
        #[serde(default)]
        machine: Option<String>,
    },
    /// `close-window`.
    CloseWindow {
        /// The window to close.
        window: WindowId,
    },
    /// `close-tab`.
    CloseTab {
        /// The tab to close.
        tab: TabId,
    },
    /// `focus-window`.
    FocusWindow {
        /// The window to raise.
        window: WindowId,
    },
    /// `focus-tab`.
    FocusTab {
        /// The tab to select.
        tab: TabId,
        /// Whether to focus its window too; `false` under `--no-focus-window`.
        #[serde(default = "focus_window_default")]
        focus_window: bool,
    },
}

/// `focus-tab` focuses its window unless its request says not to.
fn focus_window_default() -> bool {
    true
}

impl WindowCommand {
    /// The command's name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            WindowCommand::NewWindow { .. } => "new-window",
            WindowCommand::NewTab { .. } => "new-tab",
            WindowCommand::CloseWindow { .. } => "close-window",
            WindowCommand::CloseTab { .. } => "close-tab",
            WindowCommand::FocusWindow { .. } => "focus-window",
            WindowCommand::FocusTab { .. } => "focus-tab",
        }
    }

    /// The session a `new-window` or `new-tab` attaches its tab to; `None` for any other command.
    #[must_use]
    pub fn session(&self) -> Option<SessionId> {
        match self {
            WindowCommand::NewWindow { session, .. } | WindowCommand::NewTab { session, .. } => {
                *session
            }
            _ => None,
        }
    }

    /// The directory a `new-window` or `new-tab` opens its tab on; `None` for any other command.
    #[must_use]
    pub fn dir(&self) -> Option<&Path> {
        match self {
            WindowCommand::NewWindow { dir, .. } | WindowCommand::NewTab { dir, .. } => {
                dir.as_deref()
            }
            _ => None,
        }
    }

    /// The machine a `new-window` or `new-tab` names its session or directory on; `None` for this
    /// machine, and for any other command.
    #[must_use]
    pub fn machine(&self) -> Option<&str> {
        match self {
            WindowCommand::NewWindow { machine, .. } | WindowCommand::NewTab { machine, .. } => {
                machine.as_deref()
            }
            _ => None,
        }
    }

    /// Checks what the listener checks of a command before it queues it.
    ///
    /// # Errors
    ///
    /// Why the command breaks the channel's rules, for its `bad-request` answer: it carries both
    /// `session` and `dir`, a `dir` that is not absolute, or a `machine` that is empty or names
    /// neither.
    pub fn check(&self) -> Result<(), String> {
        let name = self.name();
        match (self.session(), self.dir(), self.machine()) {
            (_, _, Some("")) => Err(format!("{name}'s machine is empty")),
            (Some(_), Some(_), _) => Err(format!("{name} carries both a session and a dir")),
            (None, Some(dir), _) if !dir.is_absolute() => {
                Err(format!("{name}'s dir is not absolute"))
            }
            (None, None, Some(_)) => Err(format!("{name} names a machine but no session or dir")),
            _ => Ok(()),
        }
    }
}

/// The names of [`WindowQuery`]'s commands, by which the listener reads a request as one.
const QUERY_NAMES: [&str; 4] = ["list-windows", "get-window", "list-tabs", "get-tab"];

/// The names of [`WindowCommand`]'s commands, by which the listener reads a request as one.
const COMMAND_NAMES: [&str; 6] = [
    "new-window",
    "new-tab",
    "close-window",
    "close-tab",
    "focus-window",
    "focus-tab",
];

/// One row of `list-windows`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRow {
    /// The window's ID.
    pub id: WindowId,
    /// Whether the window is first in the stacking order.
    pub frontmost: bool,
    /// Whether the window holds the keyboard focus.
    pub focused: bool,
}

impl From<&OpenWindow> for WindowRow {
    fn from(open: &OpenWindow) -> Self {
        WindowRow {
            id: open.id,
            frontmost: open.frontmost,
            focused: open.focused,
        }
    }
}

/// One row of `list-tabs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabRow {
    /// The tab's ID.
    pub id: TabId,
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
    /// The answer to `list-windows`: every window, frontmost first.
    Windows {
        /// The windows, in stacking order.
        windows: Vec<WindowRow>,
    },
    /// The answer to `get-window`.
    Window(OpenWindow),
    /// The answer to `list-tabs`: every tab, or one window's.
    Tabs {
        /// The tabs, window by window in stacking order, each window's in tab-bar order.
        tabs: Vec<TabRow>,
    },
    /// The answer to `get-tab`.
    Tab {
        /// The tab's ID.
        id: TabId,
        /// The tab's session, `None` for an empty tab.
        session: Option<SessionId>,
        /// The tab's window.
        window: WindowId,
        /// Whether the tab is its window's selected tab.
        active: bool,
    },
    /// A front-end carried out the command it took, with what the command acted on.
    Done {
        /// The session it attached, if any.
        session: Option<SessionId>,
        /// The window it opened, closed or focused, or the window of its tab.
        window: Option<WindowId>,
        /// The tab it opened, closed or focused.
        tab: Option<TabId>,
    },
}

/// The answer to `query` over `windows`, as [`AppStateStore::open_windows`] reads them: what the
/// listener replies, and what `wolf` answers with no Wolf running, over no window.
#[must_use]
pub fn answer_query(windows: &[OpenWindow], query: WindowQuery) -> OpenReply {
    let window_of = |id: WindowId| windows.iter().find(|open| open.id == id);
    match query {
        WindowQuery::ListWindows => OpenReply::Windows {
            windows: windows.iter().map(WindowRow::from).collect(),
        },
        WindowQuery::GetWindow { window } => match window_of(window) {
            Some(open) => OpenReply::Window(open.clone()),
            None => not_found(format!("no window has ID {window}")),
        },
        WindowQuery::ListTabs { window: None } => OpenReply::Tabs {
            tabs: windows.iter().flat_map(tab_rows).collect(),
        },
        WindowQuery::ListTabs { window: Some(id) } => match window_of(id) {
            Some(open) => OpenReply::Tabs {
                tabs: tab_rows(open).collect(),
            },
            None => not_found(format!("no window has ID {id}")),
        },
        WindowQuery::GetTab { tab } => windows
            .iter()
            .find_map(|open| {
                let row = open.tabs.iter().find(|row| row.id == tab)?;
                Some(OpenReply::Tab {
                    id: tab,
                    session: row.session,
                    window: open.id,
                    active: row.active,
                })
            })
            .unwrap_or_else(|| not_found(format!("no tab has ID {tab}"))),
    }
}

/// The rows `list-tabs` gives `open`'s tabs.
fn tab_rows(open: &OpenWindow) -> impl Iterator<Item = TabRow> + '_ {
    open.tabs.iter().map(|tab| TabRow { id: tab.id })
}

/// The [`OpenReply::Error`] of an ID that names nothing.
fn not_found(message: String) -> OpenReply {
    OpenReply::Error {
        code: ErrorCode::NotFound,
        message,
    }
}

/// The [`OpenReply::Error`] of a command the listener does not carry out.
fn not_implemented(command: &str) -> OpenReply {
    OpenReply::Error {
        code: ErrorCode::NotImplemented,
        message: format!("Wolf does not carry out {command}"),
    }
}

/// The command's end of one connection.
pub struct OpenClient {
    reader: BufReader<UnixStream>,
    activation_token: Option<String>,
}

impl OpenClient {
    /// Connects to the listener in `state_dir`. No socket file, or a stale one, is
    /// [`OpenChannelError::NotListening`].
    pub fn connect(state_dir: &Path) -> Result<OpenClient, OpenChannelError> {
        let path = open_socket_path(state_dir)?;
        match UnixStream::connect(&path) {
            Ok(stream) => Ok(OpenClient {
                reader: BufReader::new(stream),
                activation_token: None,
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

    /// Has every request line sent from now on carry `token` as its activation token, or none
    /// when `token` is `None` (`specs/cli-and-file-open.md#2-the-channel`).
    pub fn set_activation_token(&mut self, token: Option<String>) {
        self.activation_token = token;
    }

    /// Sends `request` as one `open-file` request line.
    pub fn send(&mut self, request: &OpenRequest) -> Result<(), OpenChannelError> {
        self.send_line(&OpenFileLine {
            command: OPEN_FILE_COMMAND,
            request,
        })
    }

    /// Sends `query` as one request line.
    pub fn send_query(&mut self, query: &WindowQuery) -> Result<(), OpenChannelError> {
        self.send_line(query)
    }

    /// Sends `command` as one request line.
    pub fn send_command(&mut self, command: &WindowCommand) -> Result<(), OpenChannelError> {
        self.send_line(command)
    }

    fn send_line(&mut self, value: &impl Serialize) -> Result<(), OpenChannelError> {
        let mut value = serde_json::to_value(value).map_err(io::Error::other)?;
        if let (Some(token), Some(object)) = (&self.activation_token, value.as_object_mut()) {
            object.insert(ACTIVATION_TOKEN_KEY.to_owned(), token.clone().into());
        }
        let mut line = serde_json::to_vec(&value).map_err(io::Error::other)?;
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
    end: Option<WaitEnd>,
}

/// Where an [`OpenWait`] answers.
enum WaitEnd {
    /// The command's connection.
    Stream(UnixStream),
    /// A session client's wait, which its server relays to the client.
    Relayed {
        /// Ends the client's wait with a status.
        end: Box<dyn FnOnce(i32) + Send>,
        /// Whether the client is still attached.
        connected: Box<dyn Fn() -> bool + Send + Sync>,
    },
}

impl OpenWait {
    /// A session client's wait, which a server holds for it: ending it calls `end`, and it counts
    /// as connected while `connected` answers `true`.
    pub(crate) fn relayed(
        end: impl FnOnce(i32) + Send + 'static,
        connected: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            end: Some(WaitEnd::Relayed {
                end: Box::new(end),
                connected: Box::new(connected),
            }),
        }
    }

    /// Answers the command with [`OpenReply::WaitEnded`] carrying `status`, then closes.
    pub fn end(mut self, status: i32) {
        self.finish(status);
    }

    /// Whether the command still holds its end of the connection. It never blocks.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        match &self.end {
            Some(WaitEnd::Stream(stream)) => peer_connected(stream),
            Some(WaitEnd::Relayed { connected, .. }) => connected(),
            None => false,
        }
    }

    fn finish(&mut self, status: i32) {
        match self.end.take() {
            Some(WaitEnd::Stream(mut stream)) => {
                write_reply(&mut stream, &OpenReply::WaitEnded { status });
            }
            Some(WaitEnd::Relayed { end, .. }) => end(status),
            None => {}
        }
    }
}

/// Whether the peer of `stream` still holds its end of the connection, from a poll and a peek
/// that consumes nothing. It never blocks.
pub(crate) fn peer_connected(stream: &UnixStream) -> bool {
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

impl Drop for OpenWait {
    fn drop(&mut self) {
        self.finish(1);
    }
}

impl std::fmt::Debug for OpenWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenWait")
            .field("ended", &self.end.is_none())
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
    /// The activation token the request line carried, for the front-end to ask for focus with
    /// (`specs/cli-and-file-open.md#2-the-channel`).
    pub activation_token: Option<String>,
}

/// The app's end of a `new-`, `close-` or `focus-` command, which the front-end answers once
/// with what it did.
///
/// Dropping an unanswered command answers it [`ErrorCode::Unreachable`], so a command lost with
/// the app ends rather than waits out its timeout. Write errors are ignored, as [`OpenWait`]'s.
pub struct TakenCommand {
    /// The command as `wolf` sent it.
    pub command: WindowCommand,
    /// The activation token the request line carried, for the front-end to ask for focus with
    /// (`specs/cli-and-file-open.md#2-the-channel`).
    pub activation_token: Option<String>,
    reply: Option<UnixStream>,
}

impl TakenCommand {
    /// Answers the command with what it acted on, as [`OpenReply::Done`]: the session a new tab
    /// attached, `None` for a tab whose server runs inside the app or a close or focus, and the
    /// window and tab.
    pub fn done(
        mut self,
        session: Option<SessionId>,
        window: Option<WindowId>,
        tab: Option<TabId>,
    ) {
        self.answer(&OpenReply::Done {
            session,
            window,
            tab,
        });
    }

    /// Answers the command with a failure.
    pub fn fail(mut self, code: ErrorCode, message: String) {
        self.answer(&OpenReply::Error { code, message });
    }

    fn answer(&mut self, reply: &OpenReply) {
        if let Some(mut stream) = self.reply.take() {
            write_reply(&mut stream, reply);
        }
    }
}

impl Drop for TakenCommand {
    fn drop(&mut self) {
        self.answer(&OpenReply::Error {
            code: ErrorCode::Unreachable,
            message: "Wolf ended before it carried out the command".to_owned(),
        });
    }
}

impl std::fmt::Debug for TakenCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TakenCommand")
            .field("command", &self.command)
            .field("activation_token", &self.activation_token)
            .field("answered", &self.reply.is_none())
            .finish()
    }
}

/// One item of the listener's queue, in arrival order.
#[derive(Debug)]
pub enum Queued {
    /// An `open-file` request.
    Open(TakenRequest),
    /// A window or tab command, for a front-end that takes them.
    Command(TakenCommand),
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
    queue: Mutex<VecDeque<Queued>>,
    wake: WakeFn,
    /// The store `list-` and `get-` are answered from, once a front-end attaches one.
    windows: Mutex<Option<AppStateStore>>,
    /// Whether a front-end takes window commands.
    commands: AtomicBool,
}

/// The app's end: a listening socket whose taken requests a front-end drains on a wake.
///
/// Each connection is served on a thread of its own, so a client that stalls holds up no
/// other. A plain request is queued before its `Taken` reply. A wait or a command is answered
/// `Taken` first and queued after, so its final reply can never precede `Taken`; a drain right
/// after its `Taken` may miss it until the next wake. A `list-` or `get-` command is answered on
/// its connection's thread, from the store [`answer_windows_from`](Self::answer_windows_from)
/// attaches. A request it does not carry out, a query with no store attached and a command
/// before [`take_window_commands`](Self::take_window_commands) included, is answered
/// [`OpenReply::Error`] and never queued. Dropping the listener stops it and removes its socket
/// file, unless another listener has replaced that file since.
pub struct OpenListener {
    shared: Arc<Shared>,
    socket: PathBuf,
    /// Dropping it wakes the accept thread to stop, which then drops the bound socket.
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
        let bound = match bind_private(state_dir, &socket) {
            Ok(bound) => bound,
            Err(BindError::InUse) => return Err(OpenChannelError::InUse(socket)),
            Err(BindError::Io(e)) => return Err(e.into()),
        };
        let (stop, stopped) = UnixStream::pair()?;
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            wake,
            windows: Mutex::new(None),
            commands: AtomicBool::new(false),
        });
        let accept_shared = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("wolf-open-listen".to_owned())
            .spawn(move || accept_loop(&bound, &stopped, &accept_shared))?;
        Ok(OpenListener {
            shared,
            socket,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// Answers `list-` and `get-` from `store`'s [`AppStateStore::open_windows`]; until then
    /// they are answered `not-implemented`.
    pub fn answer_windows_from(&self, store: AppStateStore) {
        *self.shared.windows.lock() = Some(store);
    }

    /// Queues `new-`, `close-` and `focus-` commands for the front-end to carry out; until then
    /// they are answered `not-implemented`. A front-end that calls it drains with
    /// [`drain_queued`](Self::drain_queued).
    pub fn take_window_commands(&self) {
        self.shared.commands.store(true, Ordering::Release);
    }

    /// The requests and commands taken since the last drain, in arrival order.
    #[must_use]
    pub fn drain_queued(&self) -> Vec<Queued> {
        self.shared.queue.lock().drain(..).collect()
    }

    /// The requests taken since the last drain, in arrival order, each with its wait. A command
    /// among them is dropped, which answers it `unreachable`; a front-end that takes commands
    /// drains with [`drain_queued`](Self::drain_queued).
    #[must_use]
    pub fn drain_taken(&self) -> Vec<TakenRequest> {
        self.drain_queued()
            .into_iter()
            .filter_map(|queued| match queued {
                Queued::Open(taken) => Some(taken),
                Queued::Command(_) => None,
            })
            .collect()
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
    }
}

/// Accepts connections until `stopped` reads end of file, serving each on its own thread. After a
/// failed accept it waits [`ACCEPT_BACKOFF`] before accepting again, still stopping at once when
/// the listener is dropped. Dropping `bound` at its end removes the socket file.
fn accept_loop(bound: &BoundSocket, stopped: &UnixStream, shared: &Arc<Shared>) {
    accept_until_stopped(
        &bound.listener,
        stopped,
        ACCEPT_BACKOFF,
        "open channel",
        |stream| {
            let shared = Arc::clone(shared);
            let spawned = thread::Builder::new()
                .name("wolf-open-conn".to_owned())
                .spawn(move || serve(stream, &shared));
            if let Err(e) = spawned {
                tracing::warn!("open channel: cannot serve a connection: {e}");
            }
        },
    );
}

/// Reads one request from `stream`, queues and wakes for one it takes, and replies.
fn serve(mut stream: UnixStream, shared: &Shared) {
    if stream.set_read_timeout(Some(OPEN_REQUEST_TIMEOUT)).is_err() {
        return;
    }
    match read_request(&stream) {
        Ok((Read::Open(request), activation_token)) if request.wait => {
            write_reply(&mut stream, &OpenReply::Taken);
            let wait = OpenWait {
                end: Some(WaitEnd::Stream(stream)),
            };
            push(
                shared,
                Queued::Open(TakenRequest {
                    request,
                    wait: Some(wait),
                    activation_token,
                }),
            );
        }
        Ok((Read::Open(request), activation_token)) => {
            push(
                shared,
                Queued::Open(TakenRequest {
                    request,
                    wait: None,
                    activation_token,
                }),
            );
            write_reply(&mut stream, &OpenReply::Taken);
        }
        Ok((Read::Query(query), _)) => {
            let store = shared.windows.lock().clone();
            let reply = match store {
                Some(store) => answer_query(&store.open_windows(), query),
                None => not_implemented(query.name()),
            };
            write_reply(&mut stream, &reply);
        }
        Ok((Read::Command(command), activation_token)) => {
            if shared.commands.load(Ordering::Acquire) {
                write_reply(&mut stream, &OpenReply::Taken);
                let reply = Some(stream);
                let taken = TakenCommand {
                    command,
                    activation_token,
                    reply,
                };
                push(shared, Queued::Command(taken));
            } else {
                write_reply(&mut stream, &not_implemented(command.name()));
            }
        }
        Err(reply) => write_reply(&mut stream, &reply),
    }
}

/// Queues `queued`, then wakes the front-end.
fn push(shared: &Shared, queued: Queued) {
    shared.queue.lock().push_back(queued);
    (shared.wake)();
}

/// Writes `reply` as one line, ignoring a failure: the command may have gone.
fn write_reply(stream: &mut UnixStream, reply: &OpenReply) {
    if let Ok(mut line) = serde_json::to_vec(reply) {
        line.push(b'\n');
        let _ = stream.write_all(&line);
    }
}

/// A request as [`read_request`] reads it, by its `command`.
enum Read {
    Open(OpenRequest),
    Query(WindowQuery),
    Command(WindowCommand),
}

/// The request `stream` sends, with the activation token it carries, or the error it is answered
/// with.
fn read_request(stream: &UnixStream) -> Result<(Read, Option<String>), OpenReply> {
    let bad = |message: String| OpenReply::Error {
        code: ErrorCode::BadRequest,
        message,
    };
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
    let object = serde_json::Value::Object(object);
    let token = object
        .get(ACTIVATION_TOKEN_KEY)
        .and_then(serde_json::Value::as_str);
    let token = token.map(str::to_owned);
    match object.get("command").and_then(serde_json::Value::as_str) {
        Some(OPEN_FILE_COMMAND) => {}
        Some(name) if QUERY_NAMES.contains(&name) => {
            return serde_json::from_value(object)
                .map(|query| (Read::Query(query), token))
                .map_err(|e| bad(format!("malformed request: {e}")));
        }
        Some(name) if COMMAND_NAMES.contains(&name) => {
            return read_command(object).map(|command| (Read::Command(command), token));
        }
        Some(command) => return Err(not_implemented(command)),
        None => return Err(bad("the request names no command".to_owned())),
    }
    let request: OpenRequest =
        serde_json::from_value(object).map_err(|e| bad(format!("malformed request: {e}")))?;
    if request
        .path
        .as_deref()
        .is_some_and(|path| !path.is_absolute())
    {
        return Err(bad("the request's path is not absolute".to_owned()));
    }
    match (request.machine.as_deref(), &request.path) {
        (Some(""), _) => return Err(bad("the request's machine is empty".to_owned())),
        (Some(_), None) => return Err(bad("the request names a machine but no path".to_owned())),
        _ => {}
    }
    if request.wait && !matches!(request.target(), OpenTarget::File(_)) {
        return Err(bad("--wait needs a file".to_owned()));
    }
    Ok((Read::Open(request), token))
}

/// The window or tab command a request line's `object` holds, checked by
/// [`WindowCommand::check`].
fn read_command(object: serde_json::Value) -> Result<WindowCommand, OpenReply> {
    let bad = |message: String| OpenReply::Error {
        code: ErrorCode::BadRequest,
        message,
    };
    let command: WindowCommand =
        serde_json::from_value(object).map_err(|e| bad(format!("malformed request: {e}")))?;
    command.check().map_err(bad)?;
    Ok(command)
}

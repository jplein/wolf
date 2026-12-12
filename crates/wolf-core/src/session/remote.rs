//! A client's channels to another machine (`specs/sessions.md#remote`): [`Remote`] runs the
//! system `ssh`, or the program [`SSH_BIN_ENV`] names, with Wolf's own control socket, so every
//! channel to a machine rides one authenticated connection.
//!
//! A channel is one remote command, `wolf internal-broker` or `wolf internal-attach --session ID`,
//! whose stdin and stdout are one end of a socket pair this process keeps the other end of. The
//! command writes a line ending in [`READY`] before anything else, and a client discards what
//! precedes it, such as a login profile's output. The command line holds fixed words and a
//! session ID alone: a typed path crosses the link inside a broker message, never as shell text.
//!
//! [`Remotes`] keeps one [`Remote`] per machine, which every caller shares while its broker's
//! channel is open.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use parking_lot::Mutex;

use crate::ids::SessionId;
use crate::session::broker::{BrokerReply, BrokerRequest};
use crate::session::protocol::{EndReply, PROTOCOL_VERSION};
use crate::session::registry::Opened;
use crate::session::{
    wire, SessionDescription, SessionError, SessionListing, REQUEST_TIMEOUT_DEFAULT,
};
use crate::state::{ensure_private_dir, swap_dir_name};

/// What every remote command's first line ends with, once the command runs.
pub const READY: &str = "wolf-ready";

/// The environment variable naming the program a channel runs in place of `ssh`, when it is set
/// and not empty.
pub const SSH_BIN_ENV: &str = "WOLF_SSH_BIN";

/// The `wolf` command that serves the broker on stdio.
pub const BROKER_COMMAND: &str = "internal-broker";

/// The `wolf` command that relays stdio to a session's socket.
pub const ATTACH_COMMAND: &str = "internal-attach";

/// How long a channel waits for its ready line, and the broker's hello after it.
pub const CHANNEL_TIMEOUT: Duration = REQUEST_TIMEOUT_DEFAULT;

/// How long a broker request waits for its answer: past
/// [`RESTART_WAIT`](crate::session::registry::RESTART_WAIT) and a server's start.
pub const BROKER_TIMEOUT: Duration = Duration::from_secs(90);

/// The directory of the control sockets, under the state directory.
const SSH_DIR: &str = "ssh";

/// One `ssh` connection per machine, which every channel shares.
const CONTROL_MASTER: &str = "ControlMaster=auto";
/// How long the connection outlives its last channel, in seconds.
const CONTROL_PERSIST: &str = "ControlPersist=600";
/// A connection that would prompt fails instead.
const BATCH_MODE: &str = "BatchMode=yes";
/// How long a connection may take, in seconds.
const CONNECT_TIMEOUT: &str = "ConnectTimeout=15";
/// How often a quiet link is probed, in seconds.
const ALIVE_INTERVAL: &str = "ServerAliveInterval=15";
/// How many probes may go unanswered before the link ends.
const ALIVE_COUNT: &str = "ServerAliveCountMax=3";

/// The options every channel passes, each after `-o`.
const SSH_OPTIONS: &[&str] = &[
    CONTROL_MASTER,
    CONTROL_PERSIST,
    BATCH_MODE,
    CONNECT_TIMEOUT,
    ALIVE_INTERVAL,
    ALIVE_COUNT,
];

/// The most bytes a channel reads before its ready line.
const PREAMBLE_MAX: usize = 64 * 1024;

/// The most bytes of a channel's stderr kept for [`RemoteError::Unreachable`].
const STDERR_KEPT: usize = 4 * 1024;

/// How long a failed channel waits for `ssh` to exit before it reports what it has.
const EXIT_WAIT: Duration = Duration::from_secs(2);

/// What goes wrong on a channel to another machine.
#[derive(Debug, thiserror::Error)]
pub enum RemoteError {
    /// A local I/O failure, such as `ssh` that cannot be run.
    #[error("remote channel: {0}")]
    Io(#[from] io::Error),
    /// The channel ended, or sent no ready line within [`CHANNEL_TIMEOUT`]; what `ssh` and the
    /// remote shell wrote on stderr, else how `ssh` exited.
    #[error("the machine is unreachable: {0}")]
    Unreachable(String),
    /// The broker speaks another protocol version.
    #[error("the remote wolf speaks protocol {remote}, this client {PROTOCOL_VERSION}")]
    Version {
        /// The broker's version.
        remote: u32,
    },
    /// A message that does not decode, or one out of turn.
    #[error(transparent)]
    Session(#[from] SessionError),
    /// The broker answered `failed`; its message.
    #[error("the remote wolf: {0}")]
    Failed(String),
}

/// A client's channels to one machine: the broker's, open while it lives, and each
/// [`attach`](Self::attach)'s.
///
/// A request whose channel fails, or whose answer is late or does not decode, closes the broker's
/// channel: [`is_open`](Self::is_open) then reads false, and every later request fails at once
/// with [`RemoteError::Unreachable`], so no request reads an answer meant for an earlier one. A
/// `failed` answer leaves it open. [`Remotes`] connects a new `Remote` in place of a closed one.
pub struct Remote {
    machine: String,
    control: PathBuf,
    wolf: Option<String>,
    broker: Mutex<UnixStream>,
    closed: AtomicBool,
}

impl Remote {
    /// Opens the broker's channel to `machine`, the name given to `ssh`, with the control socket
    /// under `state_dir`, and reads the broker's hello. `wolf` is the path of the machine's
    /// `wolf`, run with no login shell; `None` finds `wolf` through the remote account's login
    /// shell.
    ///
    /// Ignores `SIGPIPE` for the process, as [`SessionClient::connect`](crate::SessionClient)
    /// does.
    ///
    /// # Errors
    ///
    /// [`RemoteError::Io`] when the control socket's directory cannot be made or `ssh` cannot be
    /// run, [`RemoteError::Unreachable`] when the channel ends before its ready line or the
    /// hello, and [`RemoteError::Version`] when the broker speaks another protocol version.
    pub fn connect(
        state_dir: &Path,
        machine: &str,
        wolf: Option<&str>,
    ) -> Result<Remote, RemoteError> {
        // SAFETY: setting a disposition to `SIG_IGN` installs no handler.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
        let ssh_dir = state_dir.join(SSH_DIR);
        ensure_private_dir(&ssh_dir)?;
        let control = control_path(state_dir, machine);
        let mut stream = channel(&control, machine, &remote_command(wolf, BROKER_COMMAND))?;
        let protocol = match wire::read_frame(&mut stream) {
            Ok(value) => match BrokerReply::decode(value)? {
                BrokerReply::Hello { protocol } => protocol,
                other => {
                    return Err(SessionError::Protocol(format!(
                        "a broker began with {other:?}, not its hello"
                    ))
                    .into())
                }
            },
            Err(e) => {
                return Err(RemoteError::Unreachable(format!(
                    "the broker on {machine} sent no hello: {e}"
                )))
            }
        };
        if protocol != PROTOCOL_VERSION {
            let _ = stream.shutdown(std::net::Shutdown::Both);
            return Err(RemoteError::Version { remote: protocol });
        }
        Ok(Remote {
            machine: machine.to_owned(),
            control,
            wolf: wolf.map(str::to_owned),
            broker: Mutex::new(stream),
            closed: AtomicBool::new(false),
        })
    }

    /// The machine, as given to [`connect`](Self::connect).
    #[must_use]
    pub fn machine(&self) -> &str {
        &self.machine
    }

    /// Whether the broker's channel is open: `false` once a request closed it, as [`Remote`]
    /// says.
    #[must_use]
    pub fn is_open(&self) -> bool {
        !self.closed.load(Ordering::Acquire)
    }

    /// Every session of the machine, as [`list_sessions`](crate::session::list_sessions) lists
    /// them there.
    ///
    /// # Errors
    ///
    /// As [`request`](Self::request).
    pub fn list(&self) -> Result<Vec<SessionListing>, RemoteError> {
        match self.request(&BrokerRequest::List)? {
            BrokerReply::Listed { sessions } => Ok(sessions),
            other => Err(out_of_turn("list", &other)),
        }
    }

    /// `dir`'s session on the machine, found or started as
    /// [`open_dir`](crate::session::registry::open_dir) finds it there. A relative `dir` is
    /// relative to the remote home.
    ///
    /// # Errors
    ///
    /// As [`request`](Self::request).
    pub fn open_dir(&self, dir: &str) -> Result<Opened, RemoteError> {
        let request = BrokerRequest::OpenDir {
            dir: dir.to_owned(),
        };
        match self.request(&request)? {
            BrokerReply::OpenedDir(opened) => Ok(opened),
            other => Err(out_of_turn("open_dir", &other)),
        }
    }

    /// Ends `session` on the machine: through its server, which answers as `end` does, or, for
    /// a saved session, by deleting its row.
    ///
    /// # Errors
    ///
    /// As [`request`](Self::request); [`RemoteError::Failed`] for a session neither running nor
    /// saved.
    pub fn end(&self, session: SessionId, force: bool) -> Result<EndReply, RemoteError> {
        match self.request(&BrokerRequest::End { session, force })? {
            BrokerReply::Ended(reply) => Ok(reply),
            other => Err(out_of_turn("end", &other)),
        }
    }

    /// `session` on the machine, as [`describe_session`](crate::session::describe_session)
    /// describes it there; `None` when no server runs it and no row saves it.
    ///
    /// # Errors
    ///
    /// As [`request`](Self::request).
    pub fn describe(&self, session: SessionId) -> Result<Option<SessionDescription>, RemoteError> {
        match self.request(&BrokerRequest::Describe { session })? {
            BrokerReply::Described(description) => Ok(description),
            other => Err(out_of_turn("describe", &other)),
        }
    }

    /// `path` on the machine, canonical, when it names a directory: absolute, relative to the
    /// remote home, or under a leading `~`.
    ///
    /// # Errors
    ///
    /// As [`request`](Self::request).
    pub fn check_dir(&self, path: &str) -> Result<Option<String>, RemoteError> {
        let request = BrokerRequest::CheckDir {
            path: path.to_owned(),
        };
        match self.request(&request)? {
            BrokerReply::CheckedDir { dir } => Ok(dir),
            other => Err(out_of_turn("check_dir", &other)),
        }
    }

    /// Ends `session` on the machine and starts it again under its ID, as
    /// [`restart`](crate::session::registry::restart) does there, as for a server of another
    /// protocol version.
    ///
    /// Front-ends reach it through [`Host::restart`](crate::session::attach::Host::restart).
    ///
    /// # Errors
    ///
    /// As [`request`](Self::request).
    pub fn restart(&self, session: SessionId, force: bool) -> Result<EndReply, RemoteError> {
        match self.request(&BrokerRequest::Restart { session, force })? {
            BrokerReply::Ended(reply) => Ok(reply),
            other => Err(out_of_turn("restart", &other)),
        }
    }

    /// Starts `session`'s server on the machine in `dir` under its ID when none runs it, as
    /// [`ensure`](crate::session::registry::ensure) does there, and leaves a running one alone.
    /// `true` when it started one. A relative `dir` is relative to the remote home.
    ///
    /// # Errors
    ///
    /// As [`request`](Self::request).
    pub fn ensure(&self, session: SessionId, dir: &str) -> Result<bool, RemoteError> {
        let request = BrokerRequest::Ensure {
            session,
            dir: dir.to_owned(),
        };
        match self.request(&request)? {
            BrokerReply::Ensured { started } => Ok(started),
            other => Err(out_of_turn("ensure", &other)),
        }
    }

    /// A channel relayed to `session`'s socket on the machine, with no read timeout, for
    /// [`SessionClient::connect`](crate::SessionClient::connect).
    ///
    /// # Errors
    ///
    /// [`RemoteError::Io`] when `ssh` cannot be run, and [`RemoteError::Unreachable`] when the
    /// channel ends before its ready line, as when no server runs the session.
    pub fn attach(&self, session: SessionId) -> Result<UnixStream, RemoteError> {
        let command = remote_command(
            self.wolf.as_deref(),
            &format!("{ATTACH_COMMAND} --session {session}"),
        );
        let stream = channel(&self.control, &self.machine, &command)?;
        stream.set_read_timeout(None)?;
        Ok(stream)
    }

    /// Sends `request` to the broker and reads its answer within [`BROKER_TIMEOUT`]. Any error
    /// but [`RemoteError::Failed`] closes the broker's channel, as [`Remote`] says.
    ///
    /// # Errors
    ///
    /// [`RemoteError::Io`] when the channel fails or the answer is late,
    /// [`RemoteError::Unreachable`] when it ended or a request closed it,
    /// [`RemoteError::Session`] for an answer that does not decode, and [`RemoteError::Failed`]
    /// for `failed`.
    fn request(&self, request: &BrokerRequest) -> Result<BrokerReply, RemoteError> {
        let mut stream = self.broker.lock();
        if self.closed.load(Ordering::Acquire) {
            return Err(RemoteError::Unreachable(format!(
                "the broker's channel to {} closed after a failed request",
                self.machine
            )));
        }
        let answer = exchange(&mut stream, request, &self.machine);
        if !matches!(answer, Ok(_) | Err(RemoteError::Failed(_))) {
            self.closed.store(true, Ordering::Release);
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        answer
    }
}

/// Every [`Remote`] of this process, one per machine, opened on first use.
///
/// [`get`](Self::get) hands every caller the one `Remote` of a machine while it is open, and
/// connects a new one once it has closed. It connects outside its lock, so a machine that waits
/// on `ssh` holds up no other, and of two connects that race the later is kept.
pub struct Remotes {
    state_dir: PathBuf,
    remote_wolf: BTreeMap<String, String>,
    open: Mutex<HashMap<String, Arc<Remote>>>,
}

impl Remotes {
    /// No `Remote` yet, each to connect with its control socket under `state_dir`, running the
    /// `wolf` path `remote_wolf` gives its machine, else `wolf` through the login shell.
    #[must_use]
    pub fn new(state_dir: PathBuf, remote_wolf: BTreeMap<String, String>) -> Remotes {
        Remotes {
            state_dir,
            remote_wolf,
            open: Mutex::new(HashMap::new()),
        }
    }

    /// The open `Remote` of `machine`, the name given to `ssh`, connecting one as
    /// [`Remote::connect`] does when there is none or it closed.
    ///
    /// # Errors
    ///
    /// As [`Remote::connect`].
    pub fn get(&self, machine: &str) -> Result<Arc<Remote>, RemoteError> {
        let open = self
            .open
            .lock()
            .get(machine)
            .filter(|remote| remote.is_open())
            .cloned();
        if let Some(remote) = open {
            return Ok(remote);
        }
        let wolf = self.remote_wolf.get(machine).map(String::as_str);
        let remote = Arc::new(Remote::connect(&self.state_dir, machine, wolf)?);
        self.open
            .lock()
            .insert(machine.to_owned(), Arc::clone(&remote));
        Ok(remote)
    }
}

/// Writes `request` on the broker's channel `stream` to `machine` and reads its answer within
/// [`BROKER_TIMEOUT`], as [`Remote::request`] reports it, closing nothing.
fn exchange(
    stream: &mut UnixStream,
    request: &BrokerRequest,
    machine: &str,
) -> Result<BrokerReply, RemoteError> {
    stream.set_read_timeout(Some(BROKER_TIMEOUT))?;
    wire::write_frame(&mut *stream, &request.encode()?)?;
    let value = match wire::read_frame(&mut *stream) {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
            return Err(RemoteError::Unreachable(format!(
                "the broker's channel to {machine} closed"
            )))
        }
        Err(e) => return Err(e.into()),
    };
    match BrokerReply::decode(value)? {
        BrokerReply::Failed { message } => Err(RemoteError::Failed(message)),
        reply => Ok(reply),
    }
}

impl Drop for Remote {
    /// Shuts the broker's channel down, which ends the remote broker.
    fn drop(&mut self) {
        let _ = self.broker.lock().shutdown(std::net::Shutdown::Both);
    }
}

/// The error of a broker that answered `what` with `answer`.
fn out_of_turn(what: &str, answer: &BrokerReply) -> RemoteError {
    SessionError::Protocol(format!("a broker answered {what} with {answer:?}")).into()
}

/// `machine`'s control socket under `state_dir`.
fn control_path(state_dir: &Path, machine: &str) -> PathBuf {
    state_dir
        .join(SSH_DIR)
        .join(swap_dir_name(Path::new(machine)))
}

/// The remote command that runs `wolf` with `args`: `path` with no login shell, else `wolf`
/// through the remote account's login shell.
fn remote_command(wolf: Option<&str>, args: &str) -> String {
    match wolf {
        Some(path) => format!("exec {} {args}", quoted(path)),
        None => format!(
            "exec \"$SHELL\" -l -c {}",
            quoted(&format!("exec wolf {args}"))
        ),
    }
}

/// `text` in POSIX single quotes.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The program a channel runs: [`SSH_BIN_ENV`]'s when it is set and not empty, else `ssh`.
fn ssh_program() -> std::ffi::OsString {
    std::env::var_os(SSH_BIN_ENV)
        .filter(|program| !program.is_empty())
        .unwrap_or_else(|| "ssh".into())
}

/// Runs `command` on `machine` over `control`, and returns this process's end of the channel
/// once its ready line arrived, with a read timeout of [`CHANNEL_TIMEOUT`].
///
/// The `Command` is dropped right after the spawn, so only `ssh` holds the other end, and a
/// channel whose `ssh` ends reads an end of file at once.
fn channel(control: &Path, machine: &str, command: &str) -> Result<UnixStream, RemoteError> {
    let (mut ours, theirs) = UnixStream::pair()?;
    let theirs_out = theirs.try_clone()?;
    let mut cmd = Command::new(ssh_program());
    cmd.arg("-S").arg(control);
    for option in SSH_OPTIONS {
        cmd.arg("-o").arg(option);
    }
    cmd.arg("-T")
        .arg("--")
        .arg(machine)
        .arg(command)
        .stdin(Stdio::from(OwnedFd::from(theirs)))
        .stdout(Stdio::from(OwnedFd::from(theirs_out)))
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    drop(cmd);
    let stderr = child.stderr.take();
    let kept = Arc::new(Mutex::new(Vec::new()));
    let (exited_tx, exited) = mpsc::channel();
    let keeper = kept.clone();
    std::thread::Builder::new()
        .name("wolf-remote-channel".to_owned())
        .spawn(move || {
            if let Some(mut stderr) = stderr {
                keep_tail(&mut stderr, &keeper);
            }
            let _ = exited_tx.send(child.wait());
        })?;
    ours.set_read_timeout(Some(CHANNEL_TIMEOUT))?;
    if matches!(read_ready(&mut ours), Ok(true)) {
        return Ok(ours);
    }
    let _ = ours.shutdown(std::net::Shutdown::Both);
    let status = exited.recv_timeout(EXIT_WAIT).ok();
    let text = String::from_utf8_lossy(&kept.lock()).trim().to_owned();
    Err(RemoteError::Unreachable(unreachable_text(
        machine, text, status,
    )))
}

/// Reads `stderr` to its end, keeping its last [`STDERR_KEPT`] bytes in `kept`.
fn keep_tail(stderr: &mut impl Read, kept: &Mutex<Vec<u8>>) {
    let mut buf = [0u8; 1024];
    loop {
        match stderr.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                let mut kept = kept.lock();
                kept.extend_from_slice(&buf[..n]);
                let over = kept.len().saturating_sub(STDERR_KEPT);
                kept.drain(..over);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// What a channel to `machine` that sent no ready line reports: what it wrote on stderr, else how
/// `ssh` exited, when it did.
fn unreachable_text(
    machine: &str,
    stderr: String,
    status: Option<io::Result<ExitStatus>>,
) -> String {
    if !stderr.is_empty() {
        return stderr;
    }
    match status {
        Some(Ok(status)) => format!("the channel to {machine} ended with {status}"),
        Some(Err(e)) => format!("the channel to {machine} ended: {e}"),
        None => format!("the channel to {machine} sent no ready line within {CHANNEL_TIMEOUT:?}"),
    }
}

/// Reads byte by byte to the first line that ends with [`READY`], discarding what precedes it, up
/// to [`PREAMBLE_MAX`] bytes. `false` when the stream ends or the bound passes first.
fn read_ready(stream: &mut UnixStream) -> io::Result<bool> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    for _ in 0..PREAMBLE_MAX {
        if stream.read(&mut byte)? == 0 {
            return Ok(false);
        }
        if byte[0] != b'\n' {
            line.push(byte[0]);
        } else if line.ends_with(READY.as_bytes()) {
            return Ok(true);
        } else {
            line.clear();
        }
    }
    Ok(false)
}

//! `wolf internal-server --dir DIR [--session ID] [--foreground]`, the process of one session's
//! server (`specs/sessions.md#the-server-process`), outside the command line's grammar and its
//! help.
//!
//! On macOS a server started from an application bundle first runs from the bundle's per-version
//! copy (the `versions` module). The server then finds its runtime ([`runtime`]),
//! detaches unless `--foreground` is given, serves its session with a [`SessionDaemon`] until the
//! session ends, and exits. The runtime and the detaching run before any thread exists, since the
//! first changes the environment and the second forks.

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::fd::{AsRawFd, FromRawFd as _, RawFd};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use wolf_core::session::{registry, SessionDaemon};
use wolf_core::{state_dir, CoreConfig, ServerOptions, SessionId};

use crate::runtime;
#[cfg(target_os = "macos")]
use crate::versions;

/// The command's name, the first argument.
pub const COMMAND: &str = "internal-server";

/// The hidden flag a bundle's `wolf` hands its per-version copy the lock's descriptor in.
#[cfg(target_os = "macos")]
pub const VERSION_LOCK_FLAG: &str = "--version-lock";

/// The session's grid width until a client resizes it.
const SERVER_COLS: u16 = 80;
/// The session's grid height until a client resizes it.
const SERVER_ROWS: u16 = 24;

/// The status line the detached server writes once it listens.
const READY_OK: &str = "ok";
/// The prefix of the status line the detached server writes when it cannot start.
const READY_ERROR: &str = "error ";

/// The command line.
pub struct Parsed {
    /// The session's directory, as given.
    pub dir: PathBuf,
    /// The session's ID, when given.
    pub session: Option<SessionId>,
    /// Whether to stay in the foreground.
    pub foreground: bool,
    /// The descriptor of the per-version copy's lock, when a bundle's `wolf` handed one.
    #[cfg(target_os = "macos")]
    pub version_lock: Option<RawFd>,
}

/// Runs `wolf internal-server` with `args`, the arguments after its name. A usage error or a
/// start failure prints `wolf internal-server: <message>` on stderr and exits 2.
pub fn main(args: &[OsString]) -> ExitCode {
    match run(args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("wolf {COMMAND}: {message}");
            ExitCode::from(2)
        }
    }
}

/// Parses `args`.
fn parse(args: &[OsString]) -> Result<Parsed, String> {
    let mut dir = None;
    let mut session = None;
    let mut foreground = false;
    #[cfg(target_os = "macos")]
    let mut version_lock = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = |name: &str| {
            rest.next()
                .cloned()
                .ok_or_else(|| format!("{name} takes a value"))
        };
        match arg.to_str() {
            Some("--dir") => dir = Some(PathBuf::from(value("--dir")?)),
            Some("--session") => {
                let text = value("--session")?;
                let parsed = text.to_str().and_then(SessionId::parse);
                session = Some(parsed.ok_or_else(|| format!("{text:?} is not a session ID"))?);
            }
            Some("--foreground") => foreground = true,
            #[cfg(target_os = "macos")]
            Some(VERSION_LOCK_FLAG) => {
                let text = value(VERSION_LOCK_FLAG)?;
                let fd = text.to_str().and_then(|t| t.parse::<RawFd>().ok());
                version_lock = Some(fd.ok_or_else(|| format!("{text:?} is not a descriptor"))?);
            }
            _ => {
                return Err(format!(
                    "unknown argument {arg:?}; usage: wolf {COMMAND} --dir DIR [--session ID] \
                     [--foreground]"
                ))
            }
        }
    }
    Ok(Parsed {
        dir: dir.ok_or("--dir is required")?,
        session,
        foreground,
        #[cfg(target_os = "macos")]
        version_lock,
    })
}

/// Starts the server and serves until its session ends.
fn run(args: &[OsString]) -> Result<ExitCode, String> {
    let parsed = parse(args)?;
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| format!("cannot resolve the wolf binary: {e}"))?;
    #[cfg(target_os = "macos")]
    versions::exec_copy_of_bundle(&exe, args)?;
    #[cfg(target_os = "macos")]
    let version_lock = versions::take_lock(&parsed)?;
    let runtime = runtime::resolve(&exe)?;
    runtime::mark_session_server();
    let state = state_dir().ok_or("no state directory: set WOLF_STATE_DIR or HOME")?;
    let session = parsed.session.unwrap_or_else(SessionId::random);
    registry::socket_path(&state, session).map_err(|e| e.to_string())?;
    let cwd = std::fs::canonicalize(&parsed.dir)
        .map_err(|e| format!("cannot resolve --dir {}: {e}", parsed.dir.display()))?;
    let (ready, log) = if parsed.foreground {
        (None, None)
    } else {
        (
            Some(detach(&state, session)?),
            Some(registry::log_path(&state, session)),
        )
    };
    wolf_core::init_tracing();
    let cfg = CoreConfig {
        init_lua: runtime.init_lua,
        cols: SERVER_COLS,
        rows: SERVER_ROWS,
        cwd,
        terminfo_dir: runtime.terminfo_dir,
    };
    let opts = ServerOptions {
        session,
        ..ServerOptions::default()
    };
    let daemon = match SessionDaemon::start(&state, cfg, opts) {
        Ok(daemon) => daemon,
        Err(e) => {
            let message = e.to_string();
            if let Some(ready) = ready {
                report(ready, &format!("{READY_ERROR}{message}"));
            }
            return Err(message);
        }
    };
    match ready {
        Some(ready) => report(ready, READY_OK),
        None => {
            let mut stdout = std::io::stdout();
            let _ = writeln!(stdout, "{session}").and_then(|()| stdout.flush());
        }
    }
    let clean = daemon.run();
    #[cfg(target_os = "macos")]
    versions::release(version_lock, &exe);
    if clean {
        if let Some(log) = log {
            let _ = std::fs::remove_file(&log);
        }
    }
    Ok(if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Writes `status` and a newline on the starter's status pipe, and closes it.
fn report(mut ready: File, status: &str) {
    let _ = writeln!(ready, "{status}");
}

/// Detaches from the starter, which must have no thread but this one.
///
/// The starter forks, then waits for the status line and exits: `0` printing `session` once the
/// server listens, `2` printing the message otherwise. Its child leaves the starter's session
/// and process group and forks again, then exits. The grandchild returns the status pipe's write
/// end, with `/dev/null` as its stdin and stdout and its log, beside the socket, as its stderr.
fn detach(state: &Path, session: SessionId) -> Result<File, String> {
    let (mut ready_rx, ready_tx) = status_pipe()?;
    // SAFETY: no other thread exists, so the child may run anything.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(format!("fork failed: {}", std::io::Error::last_os_error()));
    }
    if pid > 0 {
        drop(ready_tx);
        reap(pid);
        let ready = read_ready(&mut ready_rx);
        match ready {
            Ok(()) => {
                let mut stdout = std::io::stdout();
                let _ = writeln!(stdout, "{session}").and_then(|()| stdout.flush());
                std::process::exit(0);
            }
            Err(message) => {
                eprintln!("wolf {COMMAND}: {message}");
                std::process::exit(2);
            }
        }
    }
    drop(ready_rx);
    // SAFETY: setsid takes no pointer.
    let sid = unsafe { libc::setsid() };
    if sid < 0 {
        let e = std::io::Error::last_os_error();
        report(ready_tx, &format!("{READY_ERROR}setsid failed: {e}"));
        // SAFETY: `_exit` ends this forked child without running the starter's exit handlers.
        unsafe { libc::_exit(2) };
    }
    // SAFETY: no other thread exists in this child either.
    let pid = unsafe { libc::fork() };
    if pid != 0 {
        if pid < 0 {
            let e = std::io::Error::last_os_error();
            report(ready_tx, &format!("{READY_ERROR}fork failed: {e}"));
        }
        // SAFETY: as above; the grandchild, when there is one, holds its own status pipe.
        unsafe { libc::_exit(if pid < 0 { 2 } else { 0 }) };
    }
    if let Err(e) = redirect(state, session) {
        let message = format!("cannot redirect the server's output: {e}");
        report(ready_tx, &format!("{READY_ERROR}{message}"));
        return Err(message);
    }
    Ok(ready_tx)
}

/// A pipe whose both ends close on `exec`, so no Neovim or shell holds the starter waiting.
fn status_pipe() -> Result<(File, File), String> {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: `fds` holds the two descriptors `pipe` writes.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return Err(format!("pipe failed: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: `pipe` just made both descriptors, which nothing else owns.
    let (rx, tx) = unsafe { (File::from_raw_fd(fds[0]), File::from_raw_fd(fds[1])) };
    for file in [&rx, &tx] {
        // SAFETY: the descriptor is the open file's.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(format!("fcntl failed: {}", std::io::Error::last_os_error()));
        }
    }
    Ok((rx, tx))
}

/// Waits for the child `pid` to exit.
fn reap(pid: libc::pid_t) {
    let mut status = 0;
    // SAFETY: `status` is a valid place for the exit status.
    while unsafe { libc::waitpid(pid, &mut status, 0) } < 0 {
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return;
        }
    }
}

/// The status line on `ready_rx`: `Ok` once the server listens, else its message.
fn read_ready(ready_rx: &mut File) -> Result<(), String> {
    let mut line = String::new();
    let _ = BufReader::new(ready_rx).read_line(&mut line);
    let line = line.trim_end();
    if line == READY_OK {
        return Ok(());
    }
    match line.strip_prefix(READY_ERROR) {
        Some(message) => Err(message.to_owned()),
        None => Err("the session server exited before it listened".to_owned()),
    }
}

/// Points stdin and stdout at `/dev/null` and stderr at `session`'s log.
fn redirect(state: &Path, session: SessionId) -> std::io::Result<()> {
    let null = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/null")?;
    let log = registry::open_log(state, session)?;
    for (from, to) in [
        (null.as_raw_fd(), libc::STDIN_FILENO),
        (null.as_raw_fd(), libc::STDOUT_FILENO),
        (log.as_raw_fd(), libc::STDERR_FILENO),
    ] {
        // SAFETY: both descriptors are open; `dup2` replaces the standard one.
        if unsafe { libc::dup2(from, to) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

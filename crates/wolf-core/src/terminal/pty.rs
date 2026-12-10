//! The operating-system half of a terminal session: the pty pair, the shell process in its
//! own session and its terminal type, the window size, signals and reaping, and the shell's
//! working directory.
//!
//! There is no pty crate; this module holds every `libc` call the sessions make. See
//! `specs/terminal-panes.md#terminal-sessions`.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::ptr;

use super::TerminalCommand;
use crate::ids::{SessionId, WOLF_SESSION_ID_ENV};

/// The terminal type of Wolf's own terminfo entry, compiled from the pinned libghostty-vt.
const GHOSTTY_TERM: &str = "xterm-ghostty";

/// The terminal type a session gets without that entry, which every host database knows.
const FALLBACK_TERM: &str = "xterm-256color";

/// The entry inside a terminfo directory: ncurses' letter layout, then the hex layout that
/// macOS's ncurses writes and reads.
const GHOSTTY_ENTRY_PATHS: [&str; 2] = ["x/xterm-ghostty", "78/xterm-ghostty"];

/// The variable in which Wolf's launcher names, `:`-separated, each variable it set or changed
/// in the app's environment. See `specs/terminal-panes.md#terminal-sessions`.
const LAUNCH_ENV: &str = "WOLF_LAUNCH_ENV";

/// The prefix of the variable holding the value a [`LAUNCH_ENV`] name had before the launcher
/// changed it, present only when it was set. See `specs/terminal-panes.md#terminal-sessions`.
const LAUNCH_ENV_PRIOR_PREFIX: &str = "WOLF_LAUNCH_PRIOR_";

/// A spawned shell: its process and the pty master it talks through.
pub(crate) struct Spawned {
    pub(crate) child: Child,
    /// Non-blocking and close-on-exec.
    pub(crate) master: OwnedFd,
}

/// What a session's environment takes from its core, grouped so that `Session::start` stays
/// within clippy's argument limit.
#[derive(Clone, Copy)]
pub(crate) struct ShellEnv<'a> {
    /// Wolf's terminfo directory, which may lack the entry.
    pub(crate) terminfo: Option<&'a Path>,
    /// The session the terminal runs in.
    pub(crate) session: Option<SessionId>,
}

/// Starts `command` in `cwd` on a fresh pty of `cols` by `rows` cells, each `cell_px` pixels,
/// as the leader of a new session whose controlling terminal is the pty. The shell is
/// `xterm-ghostty` with `TERMINFO` set to `env.terminfo` when that directory holds the entry,
/// else `xterm-256color` with the inherited `TERMINFO`. `WOLF_SESSION_ID` is `env.session`, and
/// is removed when there is none. Each variable the launcher recorded in [`LAUNCH_ENV`] takes back
/// the value it had before the launcher, or is removed, and the record itself is removed.
pub(crate) fn spawn(
    command: &TerminalCommand,
    cwd: &Path,
    env: ShellEnv<'_>,
    (cols, rows): (u16, u16),
    cell_px: (u32, u32),
) -> io::Result<Spawned> {
    let (master, slave) = open_pty()?;
    set_window_size(&master, (cols, rows), cell_px)?;

    let mut cmd = Command::new(&command.program);
    cmd.args(&command.args).current_dir(cwd);
    // The launcher's variables reach no shell: each takes back its prior value or goes.
    for (name, prior) in launch_env_undo() {
        match prior {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        };
    }
    // Setting TERMINFO replaces one the app inherited, such as a Ghostty shell's.
    match ghostty_terminfo(env.terminfo) {
        Some(dir) => cmd.env("TERM", GHOSTTY_TERM).env("TERMINFO", dir),
        None => cmd.env("TERM", FALLBACK_TERM),
    };
    // Removing it keeps a value the app inherited out of a shell of a core with no session ID.
    match env.session {
        Some(id) => cmd.env(WOLF_SESSION_ID_ENV, id.to_string()),
        None => cmd.env_remove(WOLF_SESSION_ID_ENV),
    };
    cmd.env("COLORTERM", "truecolor")
        .env("TERM_PROGRAM", "Wolf")
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    // SAFETY: the hook runs in the forked child before exec and calls only setsid and ioctl,
    // which are async-signal-safe. Descriptor 0 is the slave by then.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    // Dropping the command closes the parent's copies of the slave.
    drop(cmd);
    set_nonblocking(&master)?;
    Ok(Spawned { child, master })
}

/// A fresh pty pair, `(master, slave)`, each end close-on-exec from the call that opens it, so
/// that no fork on another thread can inherit either. See
/// `specs/terminal-panes.md#terminal-sessions`.
fn open_pty() -> io::Result<(OwnedFd, OwnedFd)> {
    // SAFETY: posix_openpt takes only flags.
    let master = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    if master == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: posix_openpt succeeded, so this function owns the descriptor.
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    // SAFETY: both take an open pty master.
    if unsafe { libc::grantpt(master.as_raw_fd()) } == -1
        || unsafe { libc::unlockpt(master.as_raw_fd()) } == -1
    {
        return Err(io::Error::last_os_error());
    }
    let slave = open_slave(&master)?;
    Ok((master, slave))
}

/// The slave end of the unlocked `master`, close-on-exec, through `TIOCGPTPEER`.
#[cfg(target_os = "linux")]
fn open_slave(master: &OwnedFd) -> io::Result<OwnedFd> {
    let flags = libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC;
    // SAFETY: TIOCGPTPEER takes the flags of the descriptor it opens and returns.
    let slave = unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCGPTPEER as _, flags) };
    if slave == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the ioctl succeeded, so this function owns the descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(slave) })
}

/// The slave end of the unlocked `master`, close-on-exec, opened by the name `TIOCPTYGNAME`
/// gives.
#[cfg(target_os = "macos")]
fn open_slave(master: &OwnedFd) -> io::Result<OwnedFd> {
    let mut name = [0 as libc::c_char; 128];
    let fd = master.as_raw_fd();
    // SAFETY: TIOCPTYGNAME writes a NUL-terminated name of at most 128 bytes into `name`.
    if unsafe { libc::ioctl(fd, libc::TIOCPTYGNAME as _, name.as_mut_ptr()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let flags = libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC;
    // SAFETY: `name` is NUL-terminated.
    let slave = unsafe { libc::open(name.as_ptr(), flags) };
    if slave == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: open succeeded, so this function owns the descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(slave) })
}

/// The changes that undo the launcher's: for each name in [`LAUNCH_ENV`], its prior value or
/// `None` to remove it, and `None` for each prior and for the record itself. Empty without a
/// record.
pub(crate) fn launch_env_undo() -> Vec<(OsString, Option<OsString>)> {
    let Some(names) = std::env::var_os(LAUNCH_ENV) else {
        return Vec::new();
    };
    let mut undo = Vec::new();
    for name in names.as_bytes().split(|&byte| byte == b':') {
        if name.is_empty() || name.contains(&b'=') {
            continue;
        }
        let name = OsStr::from_bytes(name).to_os_string();
        let mut prior_name = OsString::from(LAUNCH_ENV_PRIOR_PREFIX);
        prior_name.push(&name);
        let prior = std::env::var_os(&prior_name);
        undo.push((prior_name, None));
        undo.push((name, prior));
    }
    undo.push((OsString::from(LAUNCH_ENV), None));
    undo
}

/// `dir` when it holds the compiled `xterm-ghostty` entry in either layout.
fn ghostty_terminfo(dir: Option<&Path>) -> Option<&Path> {
    dir.filter(|dir| {
        GHOSTTY_ENTRY_PATHS
            .iter()
            .any(|entry| dir.join(entry).is_file())
    })
}

/// The command a session without an explicit one runs: `$SHELL` when set and non-empty, else
/// the user's passwd shell, else `/bin/sh`; a login shell on macOS, as its terminals start.
pub(crate) fn default_command() -> TerminalCommand {
    default_command_from(
        std::env::var_os("SHELL").as_deref(),
        passwd_shell(),
        cfg!(target_os = "macos"),
    )
}

/// [`default_command`] over its inputs.
pub(crate) fn default_command_from(
    env_shell: Option<&OsStr>,
    passwd_shell: Option<PathBuf>,
    login: bool,
) -> TerminalCommand {
    let program = env_shell
        .filter(|shell| !shell.is_empty())
        .map(PathBuf::from)
        .or(passwd_shell.filter(|shell| !shell.as_os_str().is_empty()))
        .unwrap_or_else(|| PathBuf::from("/bin/sh"));
    TerminalCommand {
        program,
        args: if login {
            vec!["-l".to_owned()]
        } else {
            Vec::new()
        },
    }
}

/// The login shell in the current user's passwd entry.
fn passwd_shell() -> Option<PathBuf> {
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    // SAFETY: an all-zero passwd is a valid out-parameter.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut result: *mut libc::passwd = ptr::null_mut();
    // SAFETY: every pointer is valid for the call, and `buf` is valid for its length.
    let rc = unsafe {
        libc::getpwuid_r(
            libc::getuid(),
            &mut entry,
            buf.as_mut_ptr(),
            buf.len(),
            &mut result,
        )
    };
    if rc != 0 || result.is_null() || entry.pw_shell.is_null() {
        return None;
    }
    // SAFETY: on success `pw_shell` is a NUL-terminated string inside `buf`, still alive.
    let shell = unsafe { std::ffi::CStr::from_ptr(entry.pw_shell) };
    Some(PathBuf::from(OsStr::from_bytes(shell.to_bytes())))
}

/// The directory a pwd report names: a `file://host/path` URI, percent-decoded, or a bare
/// absolute path. A URI counts only when its host is empty, `localhost` or this machine's host
/// name, compared without case, so another host's path is `None`. `None` too for an empty
/// report or anything else.
pub(crate) fn decode_pwd(raw: &str) -> Option<PathBuf> {
    decode_pwd_on(raw, host_name().as_deref())
}

/// [`decode_pwd`] on a machine whose host name is `local`.
fn decode_pwd_on(raw: &str, local: Option<&str>) -> Option<PathBuf> {
    let path = if let Some(rest) = raw.strip_prefix("file://") {
        let slash = rest.find('/')?;
        let host = &rest[..slash];
        let local_host = host.is_empty()
            || host.eq_ignore_ascii_case("localhost")
            || local.is_some_and(|name| host.eq_ignore_ascii_case(name));
        if !local_host {
            return None;
        }
        percent_decode(&rest[slash..])
    } else if raw.starts_with('/') {
        raw.as_bytes().to_vec()
    } else {
        return None;
    };
    Some(PathBuf::from(OsString::from_vec(path)))
}

/// This machine's host name, from `gethostname`.
fn host_name() -> Option<String> {
    let mut buf = [0_u8; 256];
    // SAFETY: `buf` is valid for the length given, which leaves its last byte NUL, so the name
    // is terminated even when gethostname truncates it.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) } != 0 {
        return None;
    }
    let name = std::ffi::CStr::from_bytes_until_nul(&buf).ok()?;
    name.to_str().ok().map(str::to_owned)
}

/// Decodes `%XX` escapes; a `%` not followed by two hex digits stays as it is.
fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}

/// The operating system's view of process `pid`'s working directory.
#[cfg(target_os = "linux")]
pub(crate) fn process_cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

/// The operating system's view of process `pid`'s working directory.
#[cfg(target_os = "macos")]
pub(crate) fn process_cwd(pid: u32) -> Option<PathBuf> {
    // SAFETY: an all-zero proc_vnodepathinfo is a valid out-parameter.
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>();
    // SAFETY: `info` is valid for `size` bytes, which is what PROC_PIDVNODEPATHINFO writes.
    let written = unsafe {
        libc::proc_pidinfo(
            i32::try_from(pid).ok()?,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            ptr::addr_of_mut!(info).cast(),
            i32::try_from(size).ok()?,
        )
    };
    if usize::try_from(written).ok()? < size {
        return None;
    }
    // SAFETY: vip_path is MAXPATHLEN bytes of a NUL-terminated path, laid out contiguously.
    let path =
        unsafe { std::ffi::CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast::<libc::c_char>()) };
    let bytes = path.to_bytes();
    (!bytes.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(bytes)))
}

/// The name process `pid` was executed by: the basename of the path its `execve` was given,
/// so a program run through a symlink, such as a multi-call `coreutils`, keeps the symlink's
/// name. Linux's `comm`, which keeps the first 15 bytes. `None` for a process that is gone.
#[cfg(target_os = "linux")]
pub(crate) fn process_name(pid: libc::pid_t) -> Option<String> {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let name = comm.trim_end_matches('\n');
    (!name.is_empty()).then(|| name.to_owned())
}

/// The name process `pid` was executed by: the basename of the path its `execve` was given,
/// so a program run through a symlink, such as a multi-call `coreutils`, keeps the symlink's
/// name. Read from `KERN_PROCARGS2`. `None` for a process that is gone.
#[cfg(target_os = "macos")]
pub(crate) fn process_name(pid: libc::pid_t) -> Option<String> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size: libc::size_t = 0;
    // SAFETY: a null buffer asks KERN_PROCARGS2 for the size it needs, written to `size`.
    let sized = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            ptr::null_mut(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    if sized == -1 {
        return None;
    }
    let mut buf = vec![0u8; size];
    // SAFETY: `buf` is valid for `size` bytes, and the call writes at most `size`.
    let read = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    if read == -1 {
        return None;
    }
    // The buffer holds argc, then the path given to execve, NUL-terminated, then argv.
    let path = buf
        .get(std::mem::size_of::<libc::c_int>()..size)?
        .split(|&b| b == 0)
        .next()?;
    let name = Path::new(OsStr::from_bytes(path)).file_name()?;
    Some(name.to_string_lossy().into_owned())
}

/// Tells the pty its size, which sends the foreground process group `SIGWINCH`.
pub(crate) fn set_window_size(
    master: &OwnedFd,
    (cols, rows): (u16, u16),
    cell_px: (u32, u32),
) -> io::Result<()> {
    let size = winsize(cols, rows, cell_px);
    // SAFETY: `master` is an open pty master and TIOCSWINSZ reads one winsize.
    if unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &size) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Whether the pty's size is the one [`set_window_size`] sets for the same arguments, read
/// back with `TIOCGWINSZ`.
pub(crate) fn has_window_size(
    master: &OwnedFd,
    (cols, rows): (u16, u16),
    cell_px: (u32, u32),
) -> io::Result<bool> {
    let want = winsize(cols, rows, cell_px);
    let mut held = winsize(0, 0, (0, 0));
    // SAFETY: `master` is an open pty master and TIOCGWINSZ writes one winsize.
    if unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCGWINSZ as _, &mut held) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok((held.ws_col, held.ws_row, held.ws_xpixel, held.ws_ypixel)
        == (want.ws_col, want.ws_row, want.ws_xpixel, want.ws_ypixel))
}

/// The pty's foreground process group, from `tcgetpgrp`; `None` when the call fails.
pub(crate) fn foreground_group(master: &OwnedFd) -> Option<libc::pid_t> {
    // SAFETY: tcgetpgrp takes an open descriptor and reads nothing else.
    let group = unsafe { libc::tcgetpgrp(master.as_raw_fd()) };
    (group != -1).then_some(group)
}

/// Sends `signal` to the process group `pid` leads.
pub(crate) fn signal_group(pid: u32, signal: libc::c_int) {
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: kill takes plain values; a group that is gone is an ignored ESRCH.
        unsafe {
            libc::kill(-pid, signal);
        }
    }
}

/// The session's `exited` value: the exit code, or 128 plus the signal for a signal death.
pub(crate) fn exit_code(status: ExitStatus) -> i32 {
    status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
        .unwrap_or(-1)
}

fn winsize(cols: u16, rows: u16, (cell_w, cell_h): (u32, u32)) -> libc::winsize {
    let px = |cells: u16, cell: u32| u16::try_from(u32::from(cells) * cell).unwrap_or(u16::MAX);
    libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: px(cols, cell_w),
        ws_ypixel: px(rows, cell_h),
    }
}

pub(crate) fn set_nonblocking(fd: &OwnedFd) -> io::Result<()> {
    // SAFETY: F_GETFL and F_SETFL on a descriptor this process owns.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        if flags == -1 || libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) == -1
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
use libc::pipe2;

#[cfg(target_os = "macos")]
extern "C" {
    /// `pipe2(2)`, which macOS has from 27.0, Wolf's minimum, and the pinned `libc` declares for
    /// no Apple target.
    fn pipe2(fds: *mut libc::c_int, flags: libc::c_int) -> libc::c_int;
}

/// A close-on-exec, non-blocking pipe: `(read end, write end)`. Each end is close-on-exec from
/// the call that opens it, so that no program another thread starts can inherit either.
pub(crate) fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds: [RawFd; 2] = [-1; 2];
    // SAFETY: `fds` holds the two descriptors pipe2 writes.
    if unsafe { pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: pipe2 succeeded, so both are fresh descriptors this function now owns.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::PathBuf;

    use super::{decode_pwd_on, default_command_from};

    #[test]
    fn default_command_prefers_shell_then_passwd_then_bin_sh() {
        let passwd = || Some(PathBuf::from("/bin/passwd-shell"));
        let shell = default_command_from(Some(OsStr::new("/bin/env-shell")), passwd(), false);
        assert_eq!(
            shell.program,
            PathBuf::from("/bin/env-shell"),
            "a set $SHELL must win over the passwd entry"
        );
        let empty = default_command_from(Some(OsStr::new("")), passwd(), false);
        assert_eq!(
            empty.program,
            PathBuf::from("/bin/passwd-shell"),
            "an empty $SHELL must fall through to the passwd entry"
        );
        let unset = default_command_from(None, passwd(), false);
        assert_eq!(unset.program, PathBuf::from("/bin/passwd-shell"));
        let neither = default_command_from(None, None, false);
        assert_eq!(
            neither.program,
            PathBuf::from("/bin/sh"),
            "with neither, the shell must be /bin/sh"
        );
    }

    #[test]
    fn default_command_is_a_login_shell_only_when_asked() {
        let login = default_command_from(Some(OsStr::new("/bin/zsh")), None, true);
        assert_eq!(login.args, vec!["-l".to_owned()]);
        let plain = default_command_from(Some(OsStr::new("/bin/bash")), None, false);
        assert!(
            plain.args.is_empty(),
            "a non-login shell takes no arguments"
        );
    }

    #[test]
    fn pwd_reports_decode_to_paths() {
        let decode = |raw: &str| decode_pwd_on(raw, Some("wolf-box"));
        assert_eq!(
            decode("file:///a%20b"),
            Some(PathBuf::from("/a b")),
            "a file URI with no host names a local path, percent-decoded"
        );
        assert_eq!(
            decode("file://localhost/x"),
            Some(PathBuf::from("/x")),
            "localhost is this machine"
        );
        assert_eq!(
            decode("file://LOCALHOST/x"),
            Some(PathBuf::from("/x")),
            "localhost compares without case"
        );
        assert_eq!(
            decode("file://WOLF-BOX/x"),
            Some(PathBuf::from("/x")),
            "this machine's host name, compared without case, is local"
        );
        assert_eq!(
            decode("file://elsewhere/x"),
            None,
            "another host's path is never taken for a local one"
        );
        assert_eq!(decode("/y"), Some(PathBuf::from("/y")));
        assert_eq!(decode(""), None, "an empty report names no directory");
    }
}

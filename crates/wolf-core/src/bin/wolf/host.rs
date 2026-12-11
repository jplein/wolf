//! The command line with `--host` (`specs/wolf-command.md#2-global-flags`): the session commands
//! ask the machine's broker, and `new-window`, `new-tab`, `open-file` and the first form resolve
//! their session or path there, then go to this machine's Wolf naming the machine, which attaches
//! as Open Remote Folder does.
//!
//! The broker's channel is a [`Remote`] under this machine's state directory, so it rides the
//! control connection an application of this machine holds to the machine, when one is open. A
//! path crosses inside a broker message as typed, so a relative one resolves against the remote
//! account's home, and nothing reaches the application until the machine has answered.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use wolf_core::session::remote::{Remote, RemoteError};
use wolf_core::{ErrorCode, OpenRequest, SessionId, WindowCommand, WindowId};

use crate::{
    carry_out, check_flags, connect, converse, required_session, sessions, Action, Answer, Command,
    Failure, Flag, Parsed, DIR, FILE, FORCE, SESSION, WAIT, WINDOW,
};

/// What a command line with `--host` asks of the machine, each path as typed.
pub(crate) enum HostRequest {
    /// `list-sessions`.
    List,
    /// `new-session`, with its `--dir`.
    New(String),
    /// `get-session`.
    Get(SessionId),
    /// `delete-session`.
    Delete { session: SessionId, force: bool },
    /// `new-window`, attaching its `--session` or its `--dir`.
    NewWindow {
        session: Option<SessionId>,
        dir: Option<String>,
    },
    /// `new-tab` in its `--window`, attaching its `--session` or its `--dir`.
    NewTab {
        window: Option<WindowId>,
        session: Option<SessionId>,
        dir: Option<String>,
    },
    /// `open-file` or the first form, with its path and `--wait`.
    Open { path: String, wait: bool },
}

/// What `parsed`, which gives `--host`, asks of the machine, by the rules of
/// `specs/wolf-command.md` beyond the grammar, each path kept as typed for the machine to resolve.
pub(crate) fn check(parsed: &Parsed) -> Result<HostRequest, String> {
    let wait = parsed.has(&WAIT);
    let Some(command) = parsed.command else {
        let Some(path) = typed(parsed.path.as_ref(), "PATH")? else {
            return Err("--host needs a PATH, which opens on the machine".to_owned());
        };
        return Ok(HostRequest::Open { path, wait });
    };
    check_flags(command, parsed)?;
    let value = |flag: &Flag| parsed.values.get(flag.long);
    let session = value(&SESSION)
        .and_then(|text| text.to_str())
        .and_then(SessionId::parse);
    let dir = typed(value(&DIR), "--dir")?;
    let needs = |flag: &Flag| format!("{} needs --{}", command.name, flag.long);
    Ok(match command.action {
        Action::Query | Action::Change => return Err(local_only(command)),
        Action::Session => match command.name {
            "list-sessions" => HostRequest::List,
            "new-session" => HostRequest::New(dir.ok_or_else(|| needs(&DIR))?),
            "get-session" => HostRequest::Get(required_session(command, parsed)?),
            _ => HostRequest::Delete {
                session: required_session(command, parsed)?,
                force: parsed.has(&FORCE),
            },
        },
        Action::Create if session.is_none() && dir.is_none() => {
            return Err(attaches_nothing(command))
        }
        Action::Create if command.name == "new-window" => HostRequest::NewWindow { session, dir },
        Action::Create => HostRequest::NewTab {
            window: value(&WINDOW)
                .and_then(|text| text.to_str())
                .and_then(WindowId::parse),
            session,
            dir,
        },
        Action::Open => HostRequest::Open {
            path: typed(value(&FILE), "--file")?.ok_or_else(|| needs(&FILE))?,
            wait,
        },
    })
}

/// The usage error of `command`, which names only this machine's windows and tabs, given `--host`.
fn local_only(command: &Command) -> String {
    let name = command.name;
    format!("{name} names only this machine's windows and tabs, so it takes no --host")
}

/// The usage error of `command`, a `new-window` or `new-tab` with neither `--session` nor `--dir`,
/// given `--host`: its empty tab is this machine's.
fn attaches_nothing(command: &Command) -> String {
    let name = command.name;
    format!("{name} with --host needs --session or --dir, since an empty tab is this machine's")
}

/// `value`, which `name` gives, as text: it crosses to the machine inside a broker message.
fn typed(value: Option<&OsString>, name: &str) -> Result<Option<String>, String> {
    value
        .map(|value| {
            let text = value.to_str().map(str::to_owned);
            text.ok_or_else(|| format!("{name} must be UTF-8 to reach another machine"))
        })
        .transpose()
}

/// Answers `request` on `machine`, the name given to `ssh`, through its broker. A `new-window`,
/// a `new-tab` and an open then go to this machine's Wolf, which `state` names.
pub(crate) fn answer(state: &Path, machine: &str, request: HostRequest) -> Result<Answer, Failure> {
    let remote = connect_remote(state, machine)?;
    let fail = |e: RemoteError| unreachable(machine, &e);
    match request {
        HostRequest::List => Ok(sessions::listed(&remote.list().map_err(fail)?)),
        HostRequest::New(dir) => {
            let dir = remote_dir(&remote, machine, &dir)?;
            let session = SessionId::random();
            remote.ensure(session, &dir).map_err(fail)?;
            Ok(Answer::NewSession(session))
        }
        HostRequest::Get(session) => match remote.describe(session).map_err(fail)? {
            Some(description) => Ok(sessions::described(session, &description)),
            None => Err(not_found(machine, session)),
        },
        HostRequest::Delete { session, force } => delete(&remote, machine, session, force),
        HostRequest::NewWindow { session, dir } => {
            let (session, dir) = attached(&remote, machine, session, dir)?;
            drop(remote);
            let machine = Some(machine.to_owned());
            let command = WindowCommand::NewWindow {
                session,
                dir,
                machine,
            };
            done(state, &command)
        }
        HostRequest::NewTab {
            window,
            session,
            dir,
        } => {
            let (session, dir) = attached(&remote, machine, session, dir)?;
            drop(remote);
            let named = Some(machine.to_owned());
            let command = WindowCommand::NewTab {
                window,
                session,
                dir,
                machine: named,
            };
            done(state, &command)
        }
        HostRequest::Open { path, wait } => {
            let request = remote_open(&remote, machine, &path, wait)?;
            drop(remote);
            let unreachable = |e: wolf_core::OpenChannelError| {
                Failure::new(ErrorCode::Unreachable, e.to_string())
            };
            let mut client = connect(state, Action::Open).map_err(unreachable)?;
            converse(&mut client, &request)?;
            Ok(Answer::Opened(None))
        }
    }
}

/// The channel to `machine`'s broker under `state`, running the `wolf` path `wolf-config.yaml`'s
/// `remote-wolf` gives the machine, else `wolf` through the login shell, as an application does.
fn connect_remote(state: &Path, machine: &str) -> Result<Remote, Failure> {
    let config = match wolf_core::preferences_dir() {
        Some(dir) => wolf_core::load_or_create(&dir),
        None => wolf_core::default_config(),
    };
    let wolf = config.remote_wolf_for(machine);
    Remote::connect(state, machine, wolf).map_err(|e| unreachable(machine, &e))
}

/// `delete-session` on `machine`: refused, unless `force`, on an attached client, checked here
/// before the broker ends the session, and on what its server's `end` refuses.
fn delete(
    remote: &Remote,
    machine: &str,
    session: SessionId,
    force: bool,
) -> Result<Answer, Failure> {
    let fail = |e: RemoteError| unreachable(machine, &e);
    let description = remote.describe(session).map_err(fail)?;
    let description = description.ok_or_else(|| not_found(machine, session))?;
    let tabs = sessions::tab_rows(&description.clients);
    if !force && !tabs.is_empty() {
        let programs = &description.programs;
        return Err(sessions::refused_attached(session, &tabs, programs));
    }
    let reply = remote.end(session, force).map_err(fail)?;
    sessions::end_answer(session, &reply, &tabs)
}

/// What a `new-window` or `new-tab` attaches on `machine`: `session`, which a server runs or a row
/// saves there and which Wolf starts when it is saved, else `dir`, canonical there.
fn attached(
    remote: &Remote,
    machine: &str,
    session: Option<SessionId>,
    dir: Option<String>,
) -> Result<(Option<SessionId>, Option<PathBuf>), Failure> {
    if let Some(session) = session {
        let listed = remote.list().map_err(|e| unreachable(machine, &e))?;
        if !listed.iter().any(|row| row.id == session) {
            return Err(not_found(machine, session));
        }
        return Ok((Some(session), None));
    }
    let Some(dir) = dir else {
        return Ok((None, None));
    };
    let canonical = remote_dir(remote, machine, &dir)?;
    Ok((None, Some(PathBuf::from(canonical))))
}

/// The open request of `path` on `machine`, canonical there: a directory as it is, else a file in
/// its directory, which must be a directory there. It carries no `WOLF_SESSION_ID`, which names a
/// session of this machine.
fn remote_open(
    remote: &Remote,
    machine: &str,
    path: &str,
    wait: bool,
) -> Result<OpenRequest, Failure> {
    let checked = remote.check_dir(path);
    let (resolved, directory) = match checked.map_err(|e| unreachable(machine, &e))? {
        Some(dir) if wait => {
            let message = format!("--wait needs a file, and {dir} is a directory on {machine}");
            return Err(Failure::new(ErrorCode::Usage, message));
        }
        Some(dir) => (PathBuf::from(dir), true),
        None => (remote_file(remote, machine, path)?, false),
    };
    Ok(OpenRequest {
        path: Some(resolved),
        wait,
        session_id: None,
        machine: Some(machine.to_owned()),
        directory,
    })
}

/// `path` on `machine`, a file there: its directory, which must be a directory there, canonical,
/// joined with its name.
fn remote_file(remote: &Remote, machine: &str, path: &str) -> Result<PathBuf, Failure> {
    let given = Path::new(path);
    let Some(name) = given.file_name() else {
        let message = format!("{path} names no file on {machine}");
        return Err(Failure::new(ErrorCode::Usage, message));
    };
    let parent = given.parent().and_then(Path::to_str);
    let parent = parent.filter(|parent| !parent.is_empty()).unwrap_or(".");
    Ok(Path::new(&remote_dir(remote, machine, parent)?).join(name))
}

/// `dir` on `remote`'s machine, canonical; a usage error when it names no directory there.
fn remote_dir(remote: &Remote, machine: &str, dir: &str) -> Result<String, Failure> {
    match remote.check_dir(dir) {
        Ok(Some(canonical)) => Ok(canonical),
        Ok(None) => {
            let message = format!("{dir} is not a directory on {machine}");
            Err(Failure::new(ErrorCode::Usage, message))
        }
        Err(e) => Err(unreachable(machine, &e)),
    }
}

/// Sends `command` to this machine's Wolf and answers what its front-end reports it acted on.
fn done(state: &Path, command: &WindowCommand) -> Result<Answer, Failure> {
    let (session, window, tab) = carry_out(state, Action::Create, command)?;
    Ok(Answer::Done {
        name: command.name(),
        session,
        window,
        tab,
    })
}

/// The failure of a channel to `machine` that fails, or of its broker's answer.
fn unreachable(machine: &str, error: &RemoteError) -> Failure {
    Failure::new(ErrorCode::Unreachable, format!("{machine}: {error}"))
}

/// The failure of `session`, which names no session running or saved on `machine`.
fn not_found(machine: &str, session: SessionId) -> Failure {
    let message = format!("no session has ID {session} on {machine}");
    Failure::new(ErrorCode::NotFound, message)
}

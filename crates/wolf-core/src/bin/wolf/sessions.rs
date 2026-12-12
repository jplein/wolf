//! The session commands, `list-sessions`, `new-session`, `get-session` and `delete-session`,
//! which `wolf` answers itself from the sessions' servers and the saved state, with no
//! application (`specs/wolf-command.md#3-commands`), and the answers [`crate::host`] gives them
//! from another machine's; the check that a `new-window` or `new-tab` names a session; and a file
//! opened in a session's terminal, which goes to the session's server
//! (`specs/cli-and-file-open.md#5-opening-a-file`).
//!
//! Each talks to a server over a [`Unattached`] connection, which attaches nothing, so neither
//! asking nor opening makes `wolf` the session's driver or the session the most recently used.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::json;
use wolf_core::session::protocol::{ClientInfo, EndReply, HelloReply, PROTOCOL_VERSION};
use wolf_core::session::{
    describe_session, find_session, list_sessions, registry, SessionDescription, SessionListing,
    SessionStore, Unattached,
};
use wolf_core::{ClientOptions, ErrorCode, OpenRequest, OpenTarget, SessionId, TabId};

use crate::{Answer, Failure};

/// One attached client, as `get-session` and a refused `delete-session` list it.
#[derive(Serialize)]
pub(crate) struct TabRow {
    /// The client's tab, `None` for a client that shows the session in no tab.
    id: Option<TabId>,
    /// Whether the client is on another machine than this command.
    remote: bool,
    /// The client's machine.
    machine: String,
}

/// The failure of an `id` that names no session, running or saved.
fn not_found(id: SessionId) -> Failure {
    Failure::new(ErrorCode::NotFound, format!("no session has ID {id}"))
}

/// The failure of a session's server that cannot be reached or does not answer.
fn unreachable(id: SessionId, error: &dyn std::fmt::Display) -> Failure {
    Failure::new(
        ErrorCode::Unreachable,
        format!("the server of session {id} did not answer: {error}"),
    )
}

/// `id`'s running server over a connection that attaches nothing; `None` when none answers.
fn connect(state: &Path, id: SessionId) -> Result<Option<Unattached>, Failure> {
    Unattached::connect(state, id).map_err(|e| unreachable(id, &e))
}

/// Whether `hello`'s server speaks this build's protocol, and so answers `describe` and `open`.
fn speaks_ours(hello: &HelloReply) -> bool {
    hello.protocol == PROTOCOL_VERSION
}

/// `clients` as rows, each remote when its machine is not this one.
pub(crate) fn tab_rows(clients: &[ClientInfo]) -> Vec<TabRow> {
    let host = ClientOptions::default().machine;
    clients
        .iter()
        .map(|client| TabRow {
            id: client.tab,
            remote: client.machine != host,
            machine: client.machine.clone(),
        })
        .collect()
}

/// The text line of a tab row: its ID or `-`, its machine, and `remote` when it is.
fn tab_line(row: &TabRow) -> String {
    let id = row.id.map_or_else(|| "-".to_owned(), |id| id.to_string());
    let remote = if row.remote { " remote" } else { "" };
    format!("tab {id} {}{remote}", row.machine)
}

/// The executable that runs this command, canonical, which starts a session's server.
fn own_executable() -> Result<PathBuf, Failure> {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| {
            Failure::new(
                ErrorCode::Unreachable,
                format!("cannot find the wolf executable to start a session with: {e}"),
            )
        })
}

/// `list-sessions`: every running and saved session of `state`.
pub(crate) fn list(state: &Path) -> Answer {
    listed(&list_sessions(state))
}

/// `list-sessions`' answer of `listed`, a machine's running and saved sessions.
pub(crate) fn listed(listed: &[SessionListing]) -> Answer {
    let rows: Vec<serde_json::Value> = listed
        .iter()
        .map(|row| json!({ "id": row.id, "dir": row.dir, "running": row.running }))
        .collect();
    let lines = listed
        .iter()
        .map(|row| {
            let saved = if row.running { "" } else { " saved" };
            format!("{} {}{saved}", row.id, row.dir)
        })
        .collect();
    Answer::Session {
        json: json!({ "sessions": rows }),
        lines,
    }
}

/// `new-session`: starts a server of a new session in `dir`, absolute.
pub(crate) fn new_session(dir: &Path) -> Result<Answer, Failure> {
    let wolf = own_executable()?;
    let session = registry::start_server(&wolf, dir, None).map_err(|e| {
        Failure::new(
            ErrorCode::Unreachable,
            format!("could not start a session in {}: {e}", dir.display()),
        )
    })?;
    Ok(Answer::NewSession(session))
}

/// `get-session`: session `id`'s directory, whether it runs, and, running, whether its Neovim
/// holds an unsaved buffer, its programs and its attached clients.
pub(crate) fn get(state: &Path, id: SessionId) -> Result<Answer, Failure> {
    match describe_session(state, id).map_err(|e| unreachable(id, &e))? {
        Some(description) => Ok(described(id, &description)),
        None => Err(not_found(id)),
    }
}

/// `get-session`'s answer of session `id`, as `description` describes it.
pub(crate) fn described(id: SessionId, description: &SessionDescription) -> Answer {
    let dir = &description.dir;
    if !description.running {
        return Answer::Session {
            json: json!({
                "id": id,
                "dir": dir,
                "running": false,
                "protocol": description.protocol,
                "unsaved": description.unsaved,
                "programs": description.programs,
                "tabs": [],
            }),
            lines: vec![format!("{id} saved"), format!("dir {dir}")],
        };
    }
    let tabs = tab_rows(&description.clients);
    let mut lines = vec![format!("{id} running"), format!("dir {dir}")];
    if let Some(protocol) = description.protocol {
        lines.push(format!("protocol {protocol}"));
    }
    if description.unsaved == Some(true) {
        lines.push("unsaved".to_owned());
    }
    let programs = description.programs.iter();
    lines.extend(programs.map(|name| format!("program {name}")));
    lines.extend(tabs.iter().map(tab_line));
    Answer::Session {
        json: json!({
            "id": id,
            "dir": dir,
            "running": true,
            "protocol": description.protocol,
            "unsaved": description.unsaved,
            "programs": description.programs,
            "tabs": tabs,
        }),
        lines,
    }
}

/// `delete-session`: ends session `id`'s server, which refuses, unless `force`, on an attached
/// client, checked here before the server is asked, and on what its `end` refuses; or deletes the
/// saved row of a session no server runs.
pub(crate) fn delete(state: &Path, id: SessionId, force: bool) -> Result<Answer, Failure> {
    if let Some(unattached) = connect(state, id)? {
        return end_running(unattached, id, force);
    }
    find_session(state, id).ok_or_else(|| not_found(id))?;
    SessionStore::open(state).delete(id);
    Ok(Answer::Deleted(id))
}

/// Ends the running session `id` over `unattached`, as [`delete`] does.
fn end_running(unattached: Unattached, id: SessionId, force: bool) -> Result<Answer, Failure> {
    let hello = unattached.hello().clone();
    let tabs = tab_rows(&hello.clients);
    if !force && !tabs.is_empty() {
        return Err(refused_attached(id, &tabs, &hello.programs));
    }
    let reply = unattached.end(force);
    let reply = reply.map_err(|e| unreachable(id, &e))?;
    end_answer(id, &reply, &tabs)
}

/// The refusal of `delete-session` of session `id`, which the clients `tabs` are attached to and
/// whose terminals run `programs`.
pub(crate) fn refused_attached(id: SessionId, tabs: &[TabRow], programs: &[String]) -> Failure {
    let message = format!("session {id} has attached clients; --force ends it anyway");
    refused(message, tabs, None, None, programs)
}

/// `delete-session`'s answer of session `id`, whose server answered its `end` with `reply`, the
/// clients `tabs` attached.
pub(crate) fn end_answer(
    id: SessionId,
    reply: &EndReply,
    tabs: &[TabRow],
) -> Result<Answer, Failure> {
    if reply.ended {
        return Ok(Answer::Deleted(id));
    }
    let mut reasons = Vec::new();
    if reply.waiting {
        reasons.push("its Neovim waits on the user".to_owned());
    }
    if reply.unsaved {
        reasons.push("it holds an unsaved buffer".to_owned());
    }
    if !reply.programs.is_empty() {
        reasons.push(format!("its terminals run {}", reply.programs.join(", ")));
    }
    let message = format!(
        "session {id} was not ended: {}; --force ends it anyway",
        reasons.join("; ")
    );
    Err(refused(
        message,
        tabs,
        Some(reply.unsaved),
        Some(reply.waiting),
        &reply.programs,
    ))
}

/// A refused `delete-session`, whose JSON `error` adds what refused it.
fn refused(
    message: String,
    tabs: &[TabRow],
    unsaved: Option<bool>,
    waiting: Option<bool>,
    programs: &[String],
) -> Failure {
    let mut failure = Failure::new(ErrorCode::Refused, message);
    failure.extra.insert("tabs".to_owned(), json!(tabs));
    failure.extra.insert("unsaved".to_owned(), json!(unsaved));
    failure.extra.insert("waiting".to_owned(), json!(waiting));
    failure.extra.insert("programs".to_owned(), json!(programs));
    failure
}

/// Checks that session `id`, which a `new-window` or `new-tab` attaches, runs or is saved, before
/// the command launches Wolf. Wolf starts a saved one, since a session whose server runs inside
/// the application lists as saved and takes no other server.
pub(crate) fn check_attach(state: &Path, id: SessionId) -> Result<(), Failure> {
    match find_session(state, id) {
        Some(_) => Ok(()),
        None => Err(not_found(id)),
    }
}

/// Opens `request`'s file in the server of the session its `WOLF_SESSION_ID` names, waiting there
/// when it waits. `Ok(None)` sends the request to the application instead: it names no session,
/// no file, or a session whose server does not answer in this build's protocol.
pub(crate) fn open(state: &Path, request: &OpenRequest) -> Result<Option<Answer>, Failure> {
    let Some(session) = request.session_id else {
        return Ok(None);
    };
    let OpenTarget::File(path) = request.target() else {
        return Ok(None);
    };
    let Ok(Some(mut unattached)) = Unattached::connect(state, session) else {
        return Ok(None);
    };
    if !speaks_ours(unattached.hello()) {
        return Ok(None);
    }
    unattached
        .open(&path, request.wait)
        .map_err(|e| unreachable(session, &e))?;
    let opened = Some(Answer::Opened(Some(session)));
    if !request.wait {
        return Ok(opened);
    }
    let wait_failed = |message: String| Failure::new(ErrorCode::WaitFailed, message);
    match unattached.wait_ended() {
        Ok(0) => Ok(opened),
        Ok(status) => Err(wait_failed(format!(
            "the wait ended without the buffer closing, with status {status}"
        ))),
        Err(e) => Err(wait_failed(format!("the wait failed: {e}"))),
    }
}

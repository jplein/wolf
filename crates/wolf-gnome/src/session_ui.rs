//! The pure, GTK-free rulebook of a tab on a session server
//! (`specs/application-state.md#8-one-neovim-per-tab`): whether the app attaches its tabs to
//! session servers, how a tab's core starts, what a wake of an attached tab does, how long a
//! reconnect waits and when it stops, what a refused End Session asks, the session picker's rows
//! and activation, and what a route does with a session of another version
//! (`specs/sessions.md#versions`). The widget work lives in [`crate::tab_core`],
//! [`crate::tab_view`], [`crate::shell`] and [`crate::coordinator`].
//!
//! Its pure seams are `attaches_sessions`, `core_start`, `launch_session`, `wake_action`,
//! `retry_delay`, `gives_up`, `end_prompt`, `picker_rows`, `picker_activation`, `picker_session`,
//! `session_not_opened`, `restarts`, `restart_step` and `restart_cancelled`.

use std::time::Duration;

use wolf_core::session::protocol::EndReply;
use wolf_core::session::SessionListing;
use wolf_core::SessionId;

use crate::title::display_title;

/// End Session's refusal when the session's server gave no answer.
pub const SESSION_NOT_ENDED: &str = "Session not ended: its server gave no answer";

/// The delay before the first attempt to reattach a tab whose connection was lost.
pub const FIRST_RETRY: Duration = Duration::from_millis(500);

/// The longest delay between attempts to reattach.
pub const MAX_RETRY: Duration = Duration::from_secs(8);

/// How many attempts to reattach a tab makes before it stops and offers Start Again
/// (`specs/sessions.md#the-client`).
pub const ATTEMPT_LIMIT: u32 = 20;

/// End Session's dialog buttons, in order: the first cancels, the second ends the session.
pub const END_SESSION_BUTTONS: [&str; 2] = ["Cancel", "End Session"];

/// What ends the picker row of a saved session.
const SAVED_MARKER: &str = " (saved)";

/// The line of End Session's prompt that warns of unsaved changes.
const UNSAVED_LINE: &str = "Its unsaved changes will be lost.";

/// Which session a folder tab attaches to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabSession {
    /// Its directory's, as Open Folder finds it: the running one a client attached to last, else
    /// the saved one saved last, else a new one (`specs/sessions.md#the-registry`).
    OfDirectory,
    /// This session, started under its ID when no server answers on its socket.
    Start(SessionId),
    /// This session, only while its server runs.
    Running(SessionId),
}

/// How a tab's core starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreStart {
    /// A session server inside the app, which ends with the tab: an empty tab's, so it has a
    /// Neovim to take its colours from, and a folder tab's when the app cannot start a server.
    Served,
    /// A client of a session server, which outlives the tab.
    Attach(TabSession),
}

/// What a wake of a tab on a session does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeAction {
    /// The session runs and the connection stands: the tab goes on.
    Live,
    /// The session ended, here or in another client: the tab closes unasked.
    CloseTab,
    /// The connection was lost while the session had not ended: the tab reconnects.
    Reconnect,
}

/// The state of a tab's connection to its session, which the tab keeps between wakes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionLink {
    /// Connected, or a core with no connection.
    #[default]
    Live,
    /// Lost, and reattaching to the session's running server.
    Reconnecting,
    /// Lost, and no server runs the session: the overlay offers to start it again.
    ServerGone,
    /// Lost, and the reconnect stopped after [`ATTEMPT_LIMIT`] attempts: the overlay offers to
    /// start the session again, which attaches to a server that still runs it.
    ReconnectFailed,
    /// Lost, and the reconnect met a server of another protocol version whose restart opened no
    /// tab: the overlay says so and offers to start the session again.
    OtherVersion,
}

/// End Session's prompt to end a session anyway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndPrompt {
    /// The dialog's message.
    pub message: String,
    /// The dialog's detail.
    pub detail: String,
}

/// One row of the session picker: its text and the session it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerRow {
    /// The session's directory, home as `~`, then [`SAVED_MARKER`] for a saved session.
    pub title: String,
    /// The session the row names.
    pub session: SessionListing,
}

/// What choosing a picker row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerActivation<T> {
    /// Raise this tab, which shows the session.
    Raise(T),
    /// Attach to the session, starting its server when none runs.
    Open(SessionListing),
}

/// Whether the app can start session servers for its folder tabs: an executable `wolf` sits
/// beside the app's executable, `wolf_beside`, and that `wolf` would find a captive `init.lua`
/// for a server: `init_lua`, the value of `WOLF_INIT_LUA`, set and not empty, or the installed
/// one, `installed_init_lua`. A development build has no installed `init.lua`, so unless
/// `WOLF_INIT_LUA` names one it serves its folder tabs inside the app.
#[must_use]
pub fn attaches_sessions(
    wolf_beside: bool,
    init_lua: Option<&str>,
    installed_init_lua: bool,
) -> bool {
    let server_init = init_lua.is_some_and(|value| !value.is_empty()) || installed_init_lua;
    wolf_beside && server_init
}

/// How a tab's core starts. An `empty` tab's runs in a server inside the app. A folder tab's
/// attaches to the session it names, and to its directory's only when the app `attaches`
/// sessions, else it too runs in a server inside the app.
#[must_use]
pub fn core_start(attaches: bool, empty: bool, session: TabSession) -> CoreStart {
    if empty {
        return CoreStart::Served;
    }
    match session {
        TabSession::OfDirectory if !attaches => CoreStart::Served,
        session => CoreStart::Attach(session),
    }
}

/// The session a launch attaches a restored folder tab to: its reference's, started under its ID
/// when no server runs it, when the app `attaches` sessions and the reference names one; else its
/// directory's, which a tab served inside the app never asks for.
#[must_use]
pub fn launch_session(attaches: bool, reference: Option<SessionId>) -> TabSession {
    match reference.filter(|_| attaches) {
        Some(id) => TabSession::Start(id),
        None => TabSession::OfDirectory,
    }
}

/// The wake's action from whether the server said the session `ended` and whether the
/// connection was `lost`. An ended session's connection then closes, so `ended` wins.
#[must_use]
pub fn wake_action(ended: bool, lost: bool) -> WakeAction {
    if ended {
        return WakeAction::CloseTab;
    }
    if lost {
        return WakeAction::Reconnect;
    }
    WakeAction::Live
}

/// The delay before reattach attempt `attempt`, from 0: [`FIRST_RETRY`], doubled at each
/// attempt, up to [`MAX_RETRY`].
#[must_use]
pub fn retry_delay(attempt: u32) -> Duration {
    let factor = 1u32.checked_shl(attempt).unwrap_or(u32::MAX);
    FIRST_RETRY.saturating_mul(factor).min(MAX_RETRY)
}

/// Whether the reconnect stops before attempt `attempt`, from 0: once [`ATTEMPT_LIMIT`] attempts
/// failed.
#[must_use]
pub fn gives_up(attempt: u32) -> bool {
    attempt >= ATTEMPT_LIMIT
}

/// End Session's prompt for the server's `reply` to an end that was not forced: `None` for an
/// end that ended, one refused because Neovim waits on the user, which the user must answer
/// first, and one with no reason; otherwise the session's `title` with the unsaved changes it
/// would lose and the programs still running.
#[must_use]
pub fn end_prompt(reply: &EndReply, title: &str) -> Option<EndPrompt> {
    if reply.ended || reply.waiting {
        return None;
    }
    if !reply.unsaved && reply.programs.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    if reply.unsaved {
        lines.push(UNSAVED_LINE.to_owned());
    }
    if !reply.programs.is_empty() {
        lines.push(format!("Still running: {}.", reply.programs.join(", ")));
    }
    Some(EndPrompt {
        message: format!("End the session {title}?"),
        detail: lines.join("\n"),
    })
}

/// The picker's rows for `query`, in `sessions`' order: each session whose title holds every
/// whitespace-separated word of `query`, ignoring case, as the terminal pickers filter.
#[must_use]
pub fn picker_rows(sessions: &[SessionListing], query: &str, home: &str) -> Vec<PickerRow> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    sessions
        .iter()
        .map(|session| {
            let place = display_title(&session.dir, home);
            let marker = if session.running { "" } else { SAVED_MARKER };
            PickerRow {
                title: format!("{place}{marker}"),
                session: session.clone(),
            }
        })
        .filter(|row| {
            let lower = row.title.to_lowercase();
            words.iter().all(|word| lower.contains(word.as_str()))
        })
        .collect()
}

/// What choosing `row` does, `open` pairing the session each open tab shows with that tab.
#[must_use]
pub fn picker_activation<T: Copy>(row: &PickerRow, open: &[(SessionId, T)]) -> PickerActivation<T> {
    match open.iter().find(|(session, _)| *session == row.session.id) {
        Some((_, tab)) => PickerActivation::Raise(*tab),
        None => PickerActivation::Open(row.session.clone()),
    }
}

/// The session the picker attaches to for `listing`: a running one as it is, so no server is
/// started for it, and a saved one started under its ID.
#[must_use]
pub fn picker_session(listing: &SessionListing) -> TabSession {
    if listing.running {
        TabSession::Running(listing.id)
    } else {
        TabSession::Start(listing.id)
    }
}

/// The refusal of a session that did not open or attach for `dir`: `error` is why, as the
/// registry or the attach gave it, `""` for none.
#[must_use]
pub fn session_not_opened(dir: &str, error: &str) -> String {
    if error.is_empty() {
        format!("Session not opened for {dir}")
    } else {
        format!("Session not opened for {dir}: {error}")
    }
}

/// Restart Session's dialog buttons, in order: the first cancels, the second restarts the session
/// forced.
pub const RESTART_SESSION_BUTTONS: [&str; 2] = ["Cancel", "Restart Session"];

/// Why a session of another version opens no tab once the person cancelled its restart.
const OTHER_VERSION: &str = "it runs another version of Wolf";

/// Why a session of another version opens no tab while its Neovim waits on an answer.
const OTHER_VERSION_WAITING: &str =
    "it runs another version of Wolf, and its Neovim waits on an answer";

/// Why a session of another version opens no tab when its server did not end.
const OTHER_VERSION_NOT_ENDED: &str = "it runs another version of Wolf, and it did not end";

/// The line of Restart Session's prompt that says why it asks.
const OTHER_VERSION_LINE: &str = "It was started by another version of Wolf.";

/// What a restart's answer leads a route to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestartStep {
    /// The session ended and started again: the route attaches its tab.
    Attach,
    /// Ask whether to restart the session anyway, forced.
    Prompt(EndPrompt),
    /// Open nothing, and refuse with this text.
    Refuse(String),
}

/// Whether a route restarts the session after its tab's attach failed: when the server speaks
/// another protocol version and the route has not `restarted` it, so a route restarts a session
/// once (`specs/sessions.md#versions`).
#[must_use]
pub fn restarts(other_version: bool, restarted: bool) -> bool {
    other_version && !restarted
}

/// The step for `answer`, the server's answer to a restart of the session of `folder` or why
/// none came; `forced` is whether the restart was forced.
#[must_use]
pub fn restart_step(answer: &Result<EndReply, String>, forced: bool, folder: &str) -> RestartStep {
    let reply = match answer {
        Ok(reply) => reply,
        Err(err) => {
            let error = format!("restarting it failed: {err}");
            return RestartStep::Refuse(session_not_opened(folder, &error));
        }
    };
    if reply.ended {
        return RestartStep::Attach;
    }
    if reply.waiting {
        return RestartStep::Refuse(session_not_opened(folder, OTHER_VERSION_WAITING));
    }
    if forced || (!reply.unsaved && reply.programs.is_empty()) {
        return RestartStep::Refuse(session_not_opened(folder, OTHER_VERSION_NOT_ENDED));
    }
    let mut lines = vec![OTHER_VERSION_LINE.to_owned()];
    if reply.unsaved {
        lines.push(UNSAVED_LINE.to_owned());
    }
    if !reply.programs.is_empty() {
        lines.push(format!("Still running: {}.", reply.programs.join(", ")));
    }
    RestartStep::Prompt(EndPrompt {
        message: format!("Restart the session {folder}?"),
        detail: lines.join("\n"),
    })
}

/// The refusal of a route whose restart of the session of `folder` the person cancelled.
#[must_use]
pub fn restart_cancelled(folder: &str) -> String {
    session_not_opened(folder, OTHER_VERSION)
}

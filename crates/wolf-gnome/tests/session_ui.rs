//! Tests for the pure rules of a tab on a session server, in `wolf_gnome::session_ui`: whether
//! the app attaches its tabs to session servers, how a tab's core starts and which session a launch
//! names, what a wake of an attached tab does, how long a reconnect waits and the attempt it
//! gives up at, End Session's prompt and refusals, the session picker's rows and activation, and
//! what a route does with a session of another version. Also the overlays a lost connection
//! shows, in `wolf_gnome::liveness_ui`, `ReconnectFailed`'s once the reconnect gave up and
//! `OtherVersion`'s once its restart opened no tab included, and the primary menu's Open Remote
//! Folder…, Sessions… and End Session rows, with the commands they carry and those commands'
//! palette rows, and the empty state's buttons, with the dialogs their actions open.
//!
//! Pure: no display, no Neovim and no compositor. Every expected value is written out by hand,
//! from the constants each case names. The M, RT and VR cases share their ids and bounds with the
//! Swift tests of `AttachSeam`, `EndSessionSeam`, `SessionPickerSeam` and `RestartSeam`. Whether a
//! wake, a reconnect, the picker, an attach route and End Session's and Restart Session's dialogs
//! call these rules is the question of the person's checks and of `smoke_headless/sessions.rs`.

use std::time::Duration;

use wolf_core::session::protocol::EndReply;
use wolf_core::session::SessionListing;
use wolf_core::{Command, PaletteRowKind, SessionId};
use wolf_gnome::actions::{
    action_for_command, binding_for_action, BindingStatus, MenuItemSpec, EMPTY_STATE_BUTTONS,
    MENU_SECTIONS,
};
use wolf_gnome::command_action::{ui_action_for, ui_action_for_front_end_action, UiAction};
use wolf_gnome::liveness_ui::{link_ui, overlay_button, overlay_message, LivenessUi, OverlayMode};
use wolf_gnome::palette::{palette_action_for, palette_rows, PaletteAction};
use wolf_gnome::session_ui::{
    attaches_sessions, core_start, end_prompt, gives_up, launch_session, picker_activation,
    picker_rows, picker_session, restart_cancelled, restart_step, restarts, retry_delay,
    session_not_opened, wake_action, CoreStart, EndPrompt, PickerActivation, PickerRow,
    RestartStep, SessionLink, TabSession, WakeAction, ATTEMPT_LIMIT, FIRST_RETRY, MAX_RETRY,
    SESSION_NOT_ENDED,
};

/// M3.
#[test]
fn a_wake_closes_an_ended_session_and_reconnects_a_lost_one() {
    let rows = [
        (
            true,
            false,
            WakeAction::CloseTab,
            "a session that ended must close its tab unasked; Live means the tab stays on a \
             session that is gone",
        ),
        (
            true,
            true,
            WakeAction::CloseTab,
            "a session that ended and whose connection then closed must close its tab: Reconnect \
             means the closed connection was taken for a lost one, so the tab offers to restart a \
             session ended on purpose",
        ),
        (
            false,
            true,
            WakeAction::Reconnect,
            "a lost connection to a session that did not end must reconnect; Live means the tab \
             stays on a dead connection, and CloseTab that it closes over a running session",
        ),
        (
            false,
            false,
            WakeAction::Live,
            "a connected session that did not end must go on with the live tab",
        ),
    ];
    for (ended, lost, want, why) in rows {
        assert_eq!(
            wake_action(ended, lost),
            want,
            "wake_action(ended {ended}, lost {lost}) must be {want:?}: {why}"
        );
    }
}

/// M4.
#[test]
fn the_retry_delay_doubles_to_its_cap() {
    assert!(
        FIRST_RETRY * 4 < MAX_RETRY,
        "premise: the cap {MAX_RETRY:?} must lie above the third delay, four times \
         {FIRST_RETRY:?}, or the doubling rows read the cap"
    );
    let rows: [(u32, Duration); 4] = [
        (0, FIRST_RETRY),
        (1, FIRST_RETRY * 2),
        (2, FIRST_RETRY * 4),
        (100, MAX_RETRY),
    ];
    for (attempt, want) in rows {
        let got = retry_delay(attempt);
        assert_eq!(
            got, want,
            "attempt {attempt} must wait {want:?}; it waits {got:?}. The first delay at every \
             attempt means the delay never backs off, and one past {MAX_RETRY:?} that it is not \
             capped"
        );
    }
}

/// RT1.
#[test]
fn the_reconnect_gives_up_at_its_limit() {
    assert_eq!(
        ATTEMPT_LIMIT, 20,
        "the reconnect must give up after 20 attempts, macOS's AttachSeam.attemptLimit, so both \
         front-ends give up alike"
    );
    let got = [0, 19, 20].map(gives_up);
    assert_eq!(
        got,
        [false, false, true],
        "gives_up at attempts [0, 19, 20] must be [false, false, true]: the reconnect goes on \
         below the limit of 20 and stops at it. true at 19 means it stops one attempt early, and \
         false at 20 that it makes one attempt past the limit"
    );
}

/// The session's title every End Session case passes.
const TITLE: &str = "~/proj";

/// M5a.
#[test]
fn end_session_prompts_only_for_a_reason_the_user_can_override() {
    let ended = EndReply {
        ended: true,
        ..EndReply::default()
    };
    assert_eq!(
        end_prompt(&ended, TITLE),
        None,
        "an end that ended must prompt nothing: its tab closes"
    );
    let waiting = EndReply {
        unsaved: true,
        waiting: true,
        programs: vec!["sleep".to_owned()],
        ..EndReply::default()
    };
    assert_eq!(
        end_prompt(&waiting, TITLE),
        None,
        "an end refused because Neovim waits on the user must prompt nothing, even with unsaved \
         changes and a running program: a prompt means a forced end would discard the answer the \
         user owes Neovim"
    );
    assert_eq!(
        end_prompt(&EndReply::default(), TITLE),
        None,
        "an answer with no reason, as when the server gave none, must prompt nothing"
    );

    let unsaved = EndReply {
        unsaved: true,
        ..EndReply::default()
    };
    assert_eq!(
        end_prompt(&unsaved, TITLE),
        Some(EndPrompt {
            message: "End the session ~/proj?".to_owned(),
            detail: "Its unsaved changes will be lost.".to_owned(),
        }),
        "an end refused for unsaved changes must ask to end the session by its title, and say \
         the changes will be lost and name no program; None means the user cannot force the end"
    );
}

/// M5b.
#[test]
fn end_session_names_the_running_programs() {
    let programs = ["sleep", "make"];
    let reply = EndReply {
        programs: programs
            .iter()
            .map(|program| (*program).to_owned())
            .collect(),
        ..EndReply::default()
    };
    let detail = end_prompt(&reply, TITLE).map_or(String::new(), |prompt| prompt.detail);
    for program in programs {
        assert!(
            detail.contains(program),
            "the prompt must name the running program {program}; its detail reads {detail:?} \
             (empty when there is no prompt)"
        );
    }
    assert!(
        !detail.contains("unsaved"),
        "with nothing unsaved the prompt must not warn of unsaved changes; it reads {detail:?}"
    );
}

/// The home directory every picker case abbreviates against.
const HOME: &str = "/home/u";

/// A running session under [`HOME`] and a saved one, in the listing's order.
fn listed() -> [SessionListing; 2] {
    [
        SessionListing {
            id: SessionId::random(),
            dir: "/home/u/proj".to_owned(),
            running: true,
        },
        SessionListing {
            id: SessionId::random(),
            dir: "/home/u/old".to_owned(),
            running: false,
        },
    ]
}

/// M6a.
#[test]
fn picker_rows_title_sessions_under_home_with_a_tilde() {
    let sessions = listed();
    let rows = picker_rows(&sessions, "", HOME);
    let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(
        titles,
        ["~/proj", "~/old (saved)"],
        "the rows of a running and a saved session under home {HOME} must be titled so; \
         \"/home/u/proj\" means home is not abbreviated, and a saved title with no \" (saved)\" \
         that a saved session reads as running"
    );
    let carried: Vec<&SessionListing> = rows.iter().map(|row| &row.session).collect();
    assert_eq!(
        carried,
        [&sessions[0], &sessions[1]],
        "each row must carry its session, in the listing's order"
    );
}

/// M6b.
#[test]
fn a_session_a_tab_shows_is_raised() {
    let sessions = listed();
    let rows: Vec<PickerRow> = picker_rows(&sessions, "", HOME);
    assert_eq!(
        rows.len(),
        2,
        "premise: both sessions must have a row; the rows are {rows:?}"
    );
    let open = [(sessions[0].id, 7_u32)];
    assert_eq!(
        picker_activation(&rows[0], &open),
        PickerActivation::Raise(7),
        "choosing the running session, which tab 7 shows, must raise tab 7; Open means a second \
         tab attaches to a session a tab already shows"
    );
    assert_eq!(
        picker_activation(&rows[1], &open),
        PickerActivation::Open(sessions[1].clone()),
        "choosing the saved session, which no tab shows, must open it; Raise means a tab of \
         another session was taken for its"
    );
}

/// A row of [`tabs_attach_with_a_wolf_and_a_server_init_lua`]: the case, whether a `wolf` is
/// beside the app, `WOLF_INIT_LUA`, whether the installed `init.lua` exists, and whether tabs
/// attach.
type AttachRow<'a> = (&'a str, bool, Option<&'a str>, bool, bool);

/// S1.
#[test]
fn tabs_attach_with_a_wolf_and_a_server_init_lua() {
    let rows: [AttachRow<'_>; 5] = [
        ("a package, its init.lua installed", true, None, true, true),
        (
            "a development run that exports WOLF_INIT_LUA",
            true,
            Some("/x/init.lua"),
            false,
            true,
        ),
        (
            "no wolf beside the app",
            false,
            Some("/x/init.lua"),
            true,
            false,
        ),
        (
            "a development build, with neither init.lua",
            true,
            None,
            false,
            false,
        ),
        (
            "an empty WOLF_INIT_LUA and no installed init.lua",
            true,
            Some(""),
            false,
            false,
        ),
    ];
    for (case, wolf_beside, init_lua, installed, want) in rows {
        assert_eq!(
            attaches_sessions(wolf_beside, init_lua, installed),
            want,
            "{case} ({wolf_beside}, {init_lua:?}, {installed}) must {}attach tabs to session \
             servers. Attaching with no wolf or no init.lua for a server fails every folder tab; \
             serving them inside the app where everything is present loses the session at quit",
            if want { "" } else { "not " }
        );
    }
}

/// S2, IP4a, IP4b.
#[test]
fn a_tab_core_starts_served_or_attached() {
    let x = SessionId::random();
    // (case, attaches, empty, session, start)
    let rows: [(&str, bool, bool, TabSession, CoreStart); 6] = [
        (
            "an empty tab of an app that does not attach",
            false,
            true,
            TabSession::OfDirectory,
            CoreStart::Served,
        ),
        (
            "an empty tab of an app that attaches, even one naming a session",
            true,
            true,
            TabSession::Start(x),
            CoreStart::Served,
        ),
        (
            "a folder tab of an app that does not attach",
            false,
            false,
            TabSession::OfDirectory,
            CoreStart::Served,
        ),
        (
            "a folder tab of an app that attaches",
            true,
            false,
            TabSession::OfDirectory,
            CoreStart::Attach(TabSession::OfDirectory),
        ),
        (
            "a folder tab naming a running session, in an app that does not attach",
            false,
            false,
            TabSession::Running(x),
            CoreStart::Attach(TabSession::Running(x)),
        ),
        (
            "a folder tab naming a session to start, in an app that attaches",
            true,
            false,
            TabSession::Start(x),
            CoreStart::Attach(TabSession::Start(x)),
        ),
    ];
    for (case, attaches, empty, session, want) in rows {
        assert_eq!(
            core_start(attaches, empty, session),
            want,
            "{case} (attaches {attaches}, empty {empty}, {session:?}) must start {want:?}. \
             Attach for an empty tab gives it a folder's session; Attach(OfDirectory) in an app \
             that does not attach starts a server process it cannot start; Served for a named \
             session ignores the picker's choice"
        );
    }
}

/// S3.
#[test]
fn the_session_overlays_carry_their_message_and_button() {
    assert_eq!(
        (
            overlay_message(OverlayMode::Reconnecting),
            overlay_message(OverlayMode::ServerGone),
            overlay_message(OverlayMode::ReconnectFailed),
            overlay_message(OverlayMode::OtherVersion)
        ),
        (
            Some("Reconnecting to the session…"),
            Some("The session's server stopped"),
            Some("Could not reconnect to the session"),
            Some("The session runs another version of Wolf")
        ),
        "the reconnecting, server-gone, reconnect-failed and other-version overlays must carry \
         their own messages, as (reconnecting, server gone, reconnect failed, other version); a \
         crash's or a stall's message there misnames what happened, the server-gone one after \
         the reconnect gave up says a server stopped that may still run, and the reconnect-failed \
         one on a server of another version hides that a restart, not a retry, mends it"
    );
    let rows = [
        (OverlayMode::Hidden, None),
        (OverlayMode::Reconnecting, None),
        (OverlayMode::ServerGone, Some("Start Again")),
        (OverlayMode::ReconnectFailed, Some("Start Again")),
        (OverlayMode::OtherVersion, Some("Start Again")),
        (OverlayMode::Stalled, Some("Restart Neovim")),
        (
            OverlayMode::Crashed { retrying: true },
            Some("Restart Neovim"),
        ),
        (
            OverlayMode::Crashed { retrying: false },
            Some("Restart Neovim"),
        ),
    ];
    for (mode, want) in rows {
        assert_eq!(
            overlay_button(mode),
            want,
            "the overlay's button in {mode:?} must read {want:?}. A button while reconnecting \
             offers a restart the reconnect makes needless; Restart Neovim on a gone server \
             restarts a Neovim no server runs; None once the reconnect gave up leaves the tab \
             with no way back"
        );
    }
}

/// S4.
#[test]
fn a_lost_link_shows_its_overlay_and_paints_nothing() {
    assert_eq!(
        link_ui(SessionLink::Live),
        None,
        "a live link must leave the liveness reading to decide; Some hides a live tab under an \
         overlay"
    );
    for (link, overlay) in [
        (SessionLink::Reconnecting, OverlayMode::Reconnecting),
        (SessionLink::ServerGone, OverlayMode::ServerGone),
        (SessionLink::ReconnectFailed, OverlayMode::ReconnectFailed),
        (SessionLink::OtherVersion, OverlayMode::OtherVersion),
    ] {
        assert_eq!(
            link_ui(link),
            Some(LivenessUi {
                overlay,
                auto_restart: false,
                paint: false,
            }),
            "a {link:?} link must show {overlay:?}, with no automatic restart and no paint, since \
             no Neovim answers through the connection; another overlay misnames the state, and a \
             restart or a paint asks a connection that is gone"
        );
    }
}

/// S5.
#[test]
fn the_picker_attaches_a_running_session_and_starts_a_saved_one() {
    let [running, saved] = listed();
    assert_eq!(
        picker_session(&running),
        TabSession::Running(running.id),
        "a running session must be attached as it is; Start would start a server for a session \
         that has one"
    );
    assert_eq!(
        picker_session(&saved),
        TabSession::Start(saved.id),
        "a saved session must be started under its ID; Running would attach to no server"
    );
}

/// S6.
#[test]
fn session_refusals_name_the_directory_and_the_reason() {
    assert_eq!(
        (
            session_not_opened("/p", ""),
            session_not_opened("/p", "boom")
        ),
        (
            "Session not opened for /p".to_owned(),
            "Session not opened for /p: boom".to_owned()
        ),
        "a session that did not open must say so for its directory, with the reason after a \
         colon only when there is one, as (no reason, a reason); a trailing colon means an empty \
         reason is printed"
    );
    assert_eq!(
        SESSION_NOT_ENDED, "Session not ended: its server gave no answer",
        "End Session's refusal when the server gave no answer must read as the macOS one does"
    );
}

/// S7.
#[test]
fn the_session_rows_carry_their_commands_and_are_listed() {
    for (action, command, label, after, want) in [
        (
            "win.open-remote-folder",
            Command::OpenRemoteFolder,
            "Open Remote Folder…",
            MenuItemSpec {
                label: "Open Folder…",
                action: "win.open-folder",
            },
            UiAction::OpenRemoteFolderDialog,
        ),
        (
            "win.sessions",
            Command::Sessions,
            "Sessions…",
            MenuItemSpec {
                label: "Open Remote Folder…",
                action: "win.open-remote-folder",
            },
            UiAction::OpenSessionPicker,
        ),
        (
            "win.end-session",
            Command::EndSession,
            "End Session",
            MenuItemSpec {
                label: "Close Window",
                action: "win.close-window",
            },
            UiAction::EndSession,
        ),
    ] {
        let binding = binding_for_action(action).unwrap_or_else(|| {
            panic!("ACTION_TABLE must hold a {action} row; none means {label} has no action")
        });
        assert_eq!(
            (
                binding.command,
                binding.accel,
                binding.ctrl_fold,
                binding.status
            ),
            (Some(command), None, None, BindingStatus::MenuOnly),
            "{action} must be a menu-only row carrying {command:?} and no chord: (command, \
             accel, ctrl_fold, status). No command leaves the menu item off the path the palette \
             and the Ex-command take, Reserved hides it from the menu, and an accel takes a chord"
        );
        assert_eq!(
            action_for_command(command),
            Some(action),
            "{command:?} must be dispatched by {action}; another action means a second row \
             claims the command, and None that no row does"
        );
        let item = MenuItemSpec { label, action };
        let listed = MENU_SECTIONS
            .iter()
            .any(|section| section.items.windows(2).any(|pair| pair == [after, item]));
        assert!(
            listed,
            "one primary-menu section must list {item:?} directly after {after:?}; neither \
             holds, so the item is missing, misnamed, bound to another action or misplaced: \
             {MENU_SECTIONS:#?}"
        );
        assert_eq!(
            ui_action_for(command),
            want,
            "{command:?} must resolve to {want:?}, the action {label} ran as a command-less row; \
             another runs something else from the menu, the palette and the Ex-command"
        );
        assert_eq!(
            ui_action_for_front_end_action(action),
            None,
            "{action} carries a command, so it must not resolve as a command-less row as well; \
             Some means the menu item can run another action than the palette and the \
             Ex-command"
        );
    }
}

/// S9.
#[test]
fn the_session_commands_have_palette_rows() {
    for (command, query, display, mru_key) in [
        (
            Command::OpenRemoteFolder,
            "remote folder",
            "Open Remote Folder…",
            "open_remote_folder",
        ),
        (Command::Sessions, "sessions", "Sessions…", "sessions"),
        (
            Command::EndSession,
            "end session",
            "End Session",
            "end_session",
        ),
    ] {
        let rows = palette_rows(&[], &[], &[], query, usize::MAX);
        let row = rows
            .iter()
            .find(|row| row.command == Some(command))
            .unwrap_or_else(|| {
                panic!(
                    "palette_rows for {query:?} must hold a row of {command:?}; it holds {:?}, \
                     so the palette filtered the command out or ranks it under another title",
                    rows.iter().map(|row| &row.display).collect::<Vec<_>>()
                )
            });
        assert_eq!(
            (row.kind, row.display.as_str(), row.mru_key.as_str()),
            (PaletteRowKind::Static, display, mru_key),
            "{command:?}'s palette row must read (kind, display, mru_key) as the right side; \
             another display names it unlike the menu item, and another mru_key records it \
             under another id"
        );
        assert_eq!(
            palette_action_for(
                row.kind,
                row.command,
                row.window_index,
                row.path.as_deref(),
                row.machine.as_deref()
            ),
            PaletteAction::Dispatch(command),
            "activating {command:?}'s palette row must dispatch it; Unsupported means the row \
             does nothing"
        );
    }
}

/// S10. The empty state's buttons, top to bottom, are the primary menu's Open Folder… and Open
/// Remote Folder… items, and each one's action opens its own dialog, as the menu item does.
#[test]
fn the_empty_states_buttons_are_open_folder_above_open_remote_folder() {
    let want = [
        MenuItemSpec {
            label: "Open Folder…",
            action: "win.open-folder",
        },
        MenuItemSpec {
            label: "Open Remote Folder…",
            action: "win.open-remote-folder",
        },
    ];
    assert_eq!(
        EMPTY_STATE_BUTTONS,
        &want[..],
        "the empty state's buttons, top to bottom, must be the right side (actual, expected). \
         Another order puts Open Remote Folder… over the suggested Open Folder…, a missing row \
         drops a button, and another label or action names it unlike the menu item"
    );
    for (item, dialog) in EMPTY_STATE_BUTTONS
        .iter()
        .zip([UiAction::OpenFolderDialog, UiAction::OpenRemoteFolderDialog])
    {
        let listed = MENU_SECTIONS
            .iter()
            .any(|section| section.items.contains(item));
        assert!(
            listed,
            "the empty state's button {item:?} must be an item of a primary-menu section, so \
             the button and the menu item read alike and run one action; no section lists it: \
             {MENU_SECTIONS:#?}"
        );
        let binding = binding_for_action(item.action).unwrap_or_else(|| {
            panic!(
                "ACTION_TABLE must hold a {} row; none means the {:?} button activates an \
                 action no window installs",
                item.action, item.label
            )
        });
        let command = binding.command.unwrap_or_else(|| {
            panic!(
                "{}'s row must carry a command, through which a window resolves what the {:?} \
                 button does; it carries none: {binding:?}",
                item.action, item.label
            )
        });
        assert_eq!(
            ui_action_for(command),
            dialog,
            "the {:?} button activates {}, which carries {command:?}, so it must open {dialog:?} \
             (actual, expected); the table is right, so the button opens another dialog than \
             its label names",
            item.label,
            item.action
        );
    }
}

/// S8.
#[test]
fn a_launch_names_a_references_session_only_when_tabs_attach() {
    let x = SessionId::random();
    let rows = [
        (true, Some(x), TabSession::Start(x)),
        (false, Some(x), TabSession::OfDirectory),
        (true, None, TabSession::OfDirectory),
    ];
    for (attaches, reference, want) in rows {
        assert_eq!(
            launch_session(attaches, reference),
            want,
            "a launch (attaches {attaches}, reference {reference:?}) must name {want:?}. Start in \
             an app that does not attach attaches a tab served inside the app; OfDirectory for a \
             reference that names a session attaches to another session of its directory"
        );
    }
}

/// The folder every restart case names.
const FOLDER: &str = "~/proj";

/// A restart's answer: whether it ended, whether an unsaved buffer or a waiting Neovim refused
/// it, and the running programs that did.
fn restart_reply(ended: bool, unsaved: bool, waiting: bool, programs: &[&str]) -> EndReply {
    EndReply {
        ended,
        unsaved,
        waiting,
        programs: programs
            .iter()
            .map(|program| (*program).to_owned())
            .collect(),
    }
}

/// VR1.
#[test]
fn a_route_restarts_a_session_of_another_version_once() {
    let rows = [
        (
            false,
            false,
            false,
            "an attach that failed for another reason must not restart the session; true means \
             a server that refused for any reason is ended",
        ),
        (
            true,
            false,
            true,
            "an attach that met another version, by a route that has not restarted the session, \
             must restart it; false leaves the tab unopened with no way back",
        ),
        (
            true,
            true,
            false,
            "an attach that met another version again, after the route restarted the session, \
             must not restart it again; true restarts a session for ever",
        ),
        (
            false,
            true,
            false,
            "an attach that failed for another reason after a restart must not restart again",
        ),
    ];
    for (other_version, restarted, want, why) in rows {
        assert_eq!(
            restarts(other_version, restarted),
            want,
            "restarts(other version {other_version}, restarted {restarted}): {why}"
        );
    }
}

/// VR2.
#[test]
fn a_restart_that_ended_attaches_and_one_that_failed_refuses_saying_why() {
    for forced in [false, true] {
        assert_eq!(
            restart_step(&Ok(restart_reply(true, false, false, &[])), forced, FOLDER),
            RestartStep::Attach,
            "a restart (forced {forced}) that ended must attach the tab; a refusal or a prompt \
             leaves a restarted session with no tab"
        );
    }
    assert_eq!(
        restart_step(&Err("boom".to_owned()), false, FOLDER),
        RestartStep::Refuse("Session not opened for ~/proj: restarting it failed: boom".to_owned()),
        "a restart that got no answer must refuse, naming the folder and saying the restart \
         failed and why"
    );
}

/// VR3.
#[test]
fn a_restart_refused_for_unsaved_work_prompts_naming_it() {
    let rows = [
        (
            "an unsaved buffer",
            restart_reply(false, true, false, &[]),
            "It was started by another version of Wolf.\nIts unsaved changes will be lost.",
        ),
        (
            "running programs",
            restart_reply(false, false, false, &["sleep", "top"]),
            "It was started by another version of Wolf.\nStill running: sleep, top.",
        ),
        (
            "an unsaved buffer and running programs",
            restart_reply(false, true, false, &["sleep", "top"]),
            "It was started by another version of Wolf.\nIts unsaved changes will be lost.\n\
             Still running: sleep, top.",
        ),
    ];
    for (case, reply, detail) in rows {
        assert_eq!(
            restart_step(&Ok(reply), false, FOLDER),
            RestartStep::Prompt(EndPrompt {
                message: "Restart the session ~/proj?".to_owned(),
                detail: detail.to_owned(),
            }),
            "an unforced restart refused for {case} must ask to restart the session by its \
             folder, saying another version started it and what a restart loses; a refusal gives \
             the person no way to restart it, and End Session's message asks the wrong question"
        );
    }
}

/// VR4.
#[test]
fn a_restart_no_prompt_can_force_refuses() {
    let rows = [
        (
            "an unforced restart refused while Neovim waits, with unsaved work and a program",
            restart_reply(false, true, true, &["sleep"]),
            false,
            "Session not opened for ~/proj: it runs another version of Wolf, and its Neovim waits \
             on an answer",
        ),
        (
            "a forced restart that did not end, with unsaved work",
            restart_reply(false, true, false, &[]),
            true,
            "Session not opened for ~/proj: it runs another version of Wolf, and it did not end",
        ),
        (
            "an unforced restart that did not end, with no reason",
            restart_reply(false, false, false, &[]),
            false,
            "Session not opened for ~/proj: it runs another version of Wolf, and it did not end",
        ),
    ];
    for (case, reply, forced, text) in rows {
        assert_eq!(
            restart_step(&Ok(reply), forced, FOLDER),
            RestartStep::Refuse(text.to_owned()),
            "{case} must refuse with no prompt, naming the folder and why; a prompt after a \
             forced restart asks again for what was already forced, and one while Neovim waits \
             discards the answer it owes"
        );
    }
}

/// VR5.
#[test]
fn a_cancelled_restart_refuses_naming_the_other_version() {
    assert_eq!(
        restart_cancelled(FOLDER),
        "Session not opened for ~/proj: it runs another version of Wolf",
        "a route whose restart the person cancelled must refuse, naming the folder and saying the \
         session runs another version; no reason leaves the person guessing why no tab opened"
    );
}

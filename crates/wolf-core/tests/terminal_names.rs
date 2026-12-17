//! Real-Neovim tests of terminal names (`specs/terminal-panes.md#terminal-names`): the default
//! names a session numbers its terminals by, the drawer's included; a number never handed out
//! again after a kill; another session starting again at the bare name; another program's name
//! with the session's next number; a rename seen by a second client, trimmed; a blank rename
//! giving back the default name; a colliding rename accepted; a rename of no running terminal
//! refused; and the names and the count surviving a save and a restore of the session.
//!
//! Each case runs a `SessionServer` in process with a `SessionClient` on it, through
//! [`common::serve`], with real shells in real ptys. A terminal opens through `open_terminal` with
//! no command, so it runs the user's shell, which [`common::pin_default_shell`] pins.
//!
//! ## Premises about the components
//!
//! - A terminal's program name is the basename of the path it was started by, so the pinned
//!   `/bin/sh` is `sh` and the `sleep` found on `PATH` is `sleep`, as `terminal_list.rs` measures
//!   for `sh`.
//! - `sleep` is the first on `PATH`, since a NixOS host has no `/bin/sleep`. In the Linux dev
//!   shell it is a link to `coreutils`, which runs as `sleep` by the name it is called by.
//! - A terminal split names the window it splits, never `win: 0`, Neovim's current window, which
//!   after the drawer opens is the drawer's.
//! - A killed terminal's shell exits, and core then closes the pane that showed it
//!   (`specs/terminal-panes.md#terminal-sessions`).

mod common;

use std::path::PathBuf;

use common::{
    config_in, fresh_cwd, grid_of_win, hermetic_state_dir, pane_window, poll_until, serve,
    wait_first_pane, wake_channel, FlushWaiter, Served, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT,
};
use wolf_core::app_state::{Pane, Tab, TabTerminals, TerminalLabel};
use wolf_core::session::SessionStore;
use wolf_core::{
    ClientOptions, CoreApi, ServerOptions, SessionClient, SessionId, SessionServer,
    SplitOrientation, TerminalCommand, TerminalId, TerminalInfo, TerminalTarget,
};

/// The name C5 gives its terminal, padded as a person might type it.
const PADDED: &str = "  build  ";

/// [`PADDED`] trimmed, the name core stores.
const BUILD: &str = "build";

/// A fresh canonical cwd.
fn canonical_cwd() -> PathBuf {
    std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd")
}

/// A server on a core in `cwd` with `opts`, with the user's shell pinned to `/bin/sh`, and a
/// client connected to it.
fn serve_in(cwd: PathBuf, opts: ServerOptions) -> Served {
    common::pin_default_shell();
    serve(config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS), opts)
}

/// [`serve_in`] a fresh cwd, keeping no saved state.
fn served() -> Served {
    serve_in(canonical_cwd(), ServerOptions::default())
}

/// The `sleep` on the test's `PATH`, panicking when there is none.
fn sleep() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join("sleep"))
        .find(|sleep| sleep.is_file())
        .unwrap_or_else(|| panic!("premise: no sleep on PATH {path:?}"))
}

/// Another client of `server`, with its own waiter, once its replica holds the first flush.
fn client_of(server: &SessionServer) -> (SessionClient, FlushWaiter) {
    let (wake, waiter) = wake_channel();
    let stream = server.connect().expect("SessionServer::connect failed");
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .unwrap_or_else(|e| panic!("another SessionClient::connect failed: {e:?}"));
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    (client, waiter)
}

/// The window of the first pane, the one a fresh core's tab starts with.
fn first_window<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter) -> i64 {
    let layout = wait_first_pane(core, waiter);
    let first = layout
        .active
        .expect("wait_first_pane returned only once a pane was active");
    pane_window(&layout, first)
}

/// A vertical split of window `win`.
fn split_of(win: i64) -> TerminalTarget {
    TerminalTarget::Split {
        win,
        orientation: SplitOrientation::Vertical,
    }
}

/// Opens a terminal of the user's shell in `target`, failing when `open_terminal` returns `None`.
fn open<C: CoreApi + ?Sized>(core: &C, target: TerminalTarget) -> TerminalId {
    core.open_terminal(target, None).unwrap_or_else(|| {
        panic!("open_terminal({target:?}, None) returned None: no shell started or bound")
    })
}

/// Opens the drawer on a fresh terminal and returns it once `drawer_terminal` names it.
fn open_drawer<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter) -> TerminalId {
    assert!(
        core.toggle_terminal(),
        "premise: toggle_terminal on a tab with no drawer must start the drawer's terminal"
    );
    poll_until(
        waiter,
        "premise: drawer_terminal to name the drawer's terminal after toggle_terminal",
        || core.drawer_terminal(),
        Option::is_some,
    )
    .expect("poll_until returned only once the drawer named a terminal")
}

/// The terminal list's row for `id`, if it lists one.
fn row_of<C: CoreApi + ?Sized>(core: &C, id: TerminalId) -> Option<TerminalInfo> {
    core.terminal_list().into_iter().find(|info| info.id == id)
}

/// Polls until the terminal list holds a row for each of `ids`, and returns their names in that
/// order. Panics with the last list, as (id, name), when one is still missing.
fn names_of<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    ids: &[TerminalId],
) -> Vec<String> {
    let listed = poll_until(
        waiter,
        &format!("terminal_list to list every one of {ids:?}; the last observed is (id, name)"),
        || {
            core.terminal_list()
                .into_iter()
                .map(|info| (info.id, info.name))
                .collect::<Vec<_>>()
        },
        |listed| ids.iter().all(|id| listed.iter().any(|(at, _)| at == id)),
    );
    ids.iter()
        .map(|id| {
            listed
                .iter()
                .find(|(at, _)| at == id)
                .map(|(_, name)| name.clone())
                .expect("poll_until returned only once every id was listed")
        })
        .collect()
}

/// Polls until the terminal list names `id` as `want`, failing with `desc` and the last name it
/// listed, `None` while it lists no `id`.
fn poll_name<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    id: TerminalId,
    want: &str,
    desc: &str,
) {
    poll_until(
        waiter,
        desc,
        || row_of(core, id).map(|info| info.name),
        |name| name.as_deref() == Some(want),
    );
}

/// Polls until the client's `pane_status` of the grid showing window `win` reads `want`, failing
/// with `desc` and the last filename it read, `None` while no grid shows `win`.
fn poll_status<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    want: &str,
    desc: &str,
) {
    poll_until(
        waiter,
        desc,
        || grid_of_win(core, win).map(|grid| core.pane_status(grid).filename),
        |name| name.as_deref() == Some(want),
    );
}

/// The window the terminal list shows `id` in, polled until it shows it in one.
fn window_of<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter, id: TerminalId) -> i64 {
    poll_until(
        waiter,
        &format!("premise: terminal_list to show {id:?} in a window"),
        || row_of(core, id).and_then(|info| info.win),
        Option::is_some,
    )
    .expect("poll_until returned only once the terminal had a window")
}

/// N1. A session names its first terminal after its shell and each later one, the drawer's
/// included, after its shell with its number; a client's status bar of the drawer reads the
/// drawer terminal's name.
#[test]
fn default_names_number_each_start_the_drawer_included() {
    let served = served();
    let (client, waiter) = (&served.client, &served.waiter);
    let first = first_window(client, waiter);
    let a = open(client, TerminalTarget::Window(first));
    let b = open_drawer(client, waiter);
    let c = open(client, split_of(first));

    let names = names_of(client, waiter, &[a, b, c]);
    assert_eq!(
        names,
        ["sh", "sh (2)", "sh (3)"],
        "terminal_list must name, in the order they started, the pane's A {a:?}, the drawer's B \
         {b:?} and the split's C {c:?} as the right side; the left side is what it named them"
    );

    let drawer = window_of(client, waiter, b);
    poll_status(
        client,
        waiter,
        drawer,
        "sh (2)",
        &format!(
            "the client's pane_status of the drawer's window {drawer} to read its terminal's \
             name, sh (2); the last observed is its filename, None while no grid shows it"
        ),
    );
    served.end();
}

/// N2. A killed terminal's number is not handed out again: the terminal started after it takes
/// the next number.
#[test]
fn a_killed_terminals_number_is_not_handed_out_again() {
    let served = served();
    let (client, waiter) = (&served.client, &served.waiter);
    let first = first_window(client, waiter);
    let a = open(client, TerminalTarget::Window(first));
    let b = open(client, split_of(first));
    assert_eq!(
        names_of(client, waiter, &[a, b]),
        ["sh", "sh (2)"],
        "premise: the session's first two terminals are sh and sh (2)"
    );

    client.close_terminal(b);
    poll_until(
        waiter,
        &format!("the killed B {b:?} to leave the running terminals"),
        || client.live_terminals(),
        |live| !live.contains(&b),
    );
    let c = open(client, split_of(first));
    let names = names_of(client, waiter, &[c]);
    assert_eq!(
        names,
        ["sh (3)"],
        "the terminal started after B, sh (2), was killed must be sh (3); the left side is its \
         name. sh (2) means a killed terminal's number was handed out again"
    );
    served.end();
}

/// N3. Another session's first terminal takes the bare name again while the first session runs
/// with two.
#[test]
fn another_session_starts_again_at_the_bare_name() {
    let one = served();
    let first = first_window(&one.client, &one.waiter);
    let a = open(&one.client, TerminalTarget::Window(first));
    let b = open(&one.client, split_of(first));
    let started = names_of(&one.client, &one.waiter, &[a, b]);

    let two = served();
    let first = first_window(&two.client, &two.waiter);
    let other = open(&two.client, TerminalTarget::Window(first));
    let names = names_of(&two.client, &two.waiter, &[other]);
    assert_eq!(
        names,
        ["sh"],
        "a second session's first terminal must be sh, its count its own; the left side is its \
         name, while the first session runs the two it started, named {started:?}"
    );
    two.end();
    one.end();
}

/// N4. A terminal running another program takes that program's name with the session's next
/// number.
#[test]
fn another_program_takes_its_name_and_the_next_number() {
    let served = served();
    let (client, waiter) = (&served.client, &served.waiter);
    let first = first_window(client, waiter);
    let a = open(client, TerminalTarget::Window(first));
    let program = sleep();
    let command = TerminalCommand {
        program: program.clone(),
        args: vec!["1000".to_owned()],
    };
    let other = client
        .open_terminal(split_of(first), Some(command))
        .unwrap_or_else(|| {
            panic!(
                "open_terminal of {} returned None: no program started or bound",
                program.display()
            )
        });
    let names = names_of(client, waiter, &[a, other]);
    assert_eq!(
        names,
        ["sh", "sleep (2)"],
        "a shell's terminal then one running {} must be named as the right side; the left side \
         is what terminal_list named them",
        program.display()
    );
    served.end();
}

/// N5. A rename through one client is trimmed, and another client of the session lists it and
/// shows it in the terminal pane's status bar.
#[test]
fn a_rename_is_seen_by_a_second_client() {
    let served = served();
    let (client, waiter) = (&served.client, &served.waiter);
    let first = first_window(client, waiter);
    let a = open(client, TerminalTarget::Window(first));
    assert_eq!(
        names_of(client, waiter, &[a]),
        ["sh"],
        "premise: the session's first terminal is sh"
    );
    assert!(
        client.rename_terminal(a, PADDED),
        "rename_terminal({a:?}, {PADDED:?}) of a running terminal must answer true"
    );

    let (other, other_waiter) = client_of(&served.server);
    poll_name(
        &other,
        &other_waiter,
        a,
        BUILD,
        &format!(
            "the second client's terminal_list to name A {BUILD:?}, the rename {PADDED:?} \
             trimmed; the last observed is its name"
        ),
    );
    poll_status(
        &other,
        &other_waiter,
        first,
        BUILD,
        &format!(
            "the second client's pane_status of A's window {first} to read {BUILD:?}; the last \
             observed is its filename, None while no grid shows it"
        ),
    );
    drop(other);
    drop(other_waiter);
    served.end();
}

/// N6. A rename to a blank or an empty name gives the terminal back its default name, which
/// keeps its number.
#[test]
fn an_empty_rename_restores_the_default_name() {
    let served = served();
    let (client, waiter) = (&served.client, &served.waiter);
    let first = first_window(client, waiter);
    let a = open(client, TerminalTarget::Window(first));
    let b = open(client, split_of(first));
    assert_eq!(
        names_of(client, waiter, &[a, b]),
        ["sh", "sh (2)"],
        "premise: the session's first two terminals are sh and sh (2)"
    );

    for (typed, want) in [("x", "x"), ("   ", "sh (2)"), ("", "sh (2)")] {
        assert!(
            client.rename_terminal(b, typed),
            "rename_terminal({b:?}, {typed:?}) of a running terminal must answer true"
        );
        poll_name(
            client,
            waiter,
            b,
            want,
            &format!(
                "terminal_list to name B {want:?} after its rename to {typed:?}; the last \
                 observed is its name"
            ),
        );
    }
    served.end();
}

/// N7. A rename to another terminal's name is accepted, and both terminals then hold it.
#[test]
fn a_colliding_rename_is_accepted() {
    let served = served();
    let (client, waiter) = (&served.client, &served.waiter);
    let first = first_window(client, waiter);
    let a = open(client, TerminalTarget::Window(first));
    let b = open(client, split_of(first));
    assert_eq!(
        names_of(client, waiter, &[a, b]),
        ["sh", "sh (2)"],
        "premise: the session's first two terminals are sh and sh (2)"
    );

    assert!(
        client.rename_terminal(b, "sh"),
        "rename_terminal({b:?}, \"sh\") must answer true though A {a:?} is named sh"
    );
    poll_name(
        client,
        waiter,
        b,
        "sh",
        "terminal_list to name B sh after its rename to A's name; the last observed is its name",
    );
    assert_eq!(
        names_of(client, waiter, &[a, b]),
        ["sh", "sh"],
        "A and B must both be named sh after B's rename to A's name; the left side is their names"
    );
    served.end();
}

/// The (number, name) of every terminal pane in `tab`, sorted.
fn terminal_labels(tab: &Tab) -> Vec<(Option<u64>, Option<String>)> {
    let mut labels: Vec<_> = tab
        .content
        .root
        .as_ref()
        .map(|root| {
            root.panes()
                .into_iter()
                .filter_map(|pane| match pane {
                    Pane::Terminal { number, name, .. } => Some((*number, name.clone())),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    labels.sort();
    labels
}

/// N8. A session's saved tab holds each terminal pane's number and name, the open drawer's, and
/// the count of terminals started, and a server started on that row restores them: the
/// terminals keep their names and numbers, and the next terminal counts on past every number
/// handed out, a killed one's included.
#[test]
fn names_and_the_count_survive_a_save_and_restore() {
    let state = tempfile::tempdir_in(hermetic_state_dir())
        .expect("failed to create the store's dir in the throwaway state dir");
    let session = SessionId::random();
    let options = || ServerOptions {
        state: Some(state.path().to_owned()),
        session,
        ..ServerOptions::default()
    };
    let cwd = canonical_cwd();
    let served = serve_in(cwd.clone(), options());
    let (client, waiter) = (&served.client, &served.waiter);
    let first = first_window(client, waiter);
    let a = open(client, split_of(first));
    let b = open_drawer(client, waiter);
    let c = open(client, split_of(first));
    let d = open(client, split_of(first));
    assert_eq!(
        names_of(client, waiter, &[a, b, c, d]),
        ["sh", "sh (2)", "sh (3)", "sh (4)"],
        "premise: the session's terminals A, the drawer's B, C and D are numbered 1 to 4"
    );
    client.close_terminal(d);
    poll_until(
        waiter,
        &format!("the killed D {d:?} to leave the running terminals"),
        || client.live_terminals(),
        |live| !live.contains(&d),
    );
    assert!(
        client.rename_terminal(a, BUILD),
        "rename_terminal({a:?}, {BUILD:?}) of a running terminal must answer true"
    );

    let store = SessionStore::open(state.path());
    let want_terminals = Some(TabTerminals {
        started: 4,
        drawer: Some(TerminalLabel {
            number: 2,
            name: None,
        }),
    });
    let want_panes = vec![(Some(1), Some(BUILD.to_owned())), (Some(3), None)];
    let row = poll_until(
        waiter,
        &format!(
            "the saved row to hold the terminals {want_terminals:?} and the terminal panes \
             {want_panes:?}, as (number, name); the last observed is the row, None while there \
             is none"
        ),
        || store.read(session),
        |row| {
            row.as_ref().is_some_and(|row| {
                row.tab.content.terminals == want_terminals
                    && terminal_labels(&row.tab) == want_panes
            })
        },
    )
    .expect("poll_until returned only once the row was there");

    served.end();
    assert!(
        store.write(session, &row.directory, &row.tab),
        "premise: writing back the row the ended session deleted must commit"
    );

    let restored = serve_in(cwd, options());
    let (client, waiter) = (&restored.client, &restored.waiter);
    let listed = poll_until(
        waiter,
        "the restored session to list the two pane terminals and the drawer's; the last \
         observed is (name, in the drawer)",
        || {
            let mut rows: Vec<_> = client
                .terminal_list()
                .into_iter()
                .map(|info| (info.name, info.in_drawer))
                .collect();
            rows.sort();
            rows
        },
        |rows| rows.len() == 3 && rows.iter().any(|(_, in_drawer)| *in_drawer),
    );
    assert_eq!(
        listed,
        [
            (BUILD.to_owned(), false),
            ("sh (2)".to_owned(), true),
            ("sh (3)".to_owned(), false),
        ],
        "the restored terminals must keep their saved names, (name, in the drawer) as the right \
         side: the renamed A, the drawer's B and C. Fresh numbers mean the panes or the drawer \
         restored without their saved number and name"
    );

    let build = client
        .terminal_list()
        .into_iter()
        .find(|info| info.name == BUILD)
        .and_then(|info| info.win)
        .expect("the restored build terminal is shown in a window");
    let next = open(client, split_of(build));
    let names = names_of(client, waiter, &[next]);
    assert_eq!(
        names,
        ["sh (5)"],
        "the restored session's next terminal must be sh (5), past the saved count of 4; the \
         left side is its name. sh (4) means the restore did not raise the count to the saved \
         one, and a lower number one handed out again"
    );
    restored.end();
}

/// N9. A rename of an id no running terminal has is refused.
#[test]
fn a_rename_of_no_running_terminal_is_refused() {
    let served = served();
    let renamed = served.client.rename_terminal(TerminalId(u64::MAX), "x");
    assert!(
        !renamed,
        "rename_terminal of an id no terminal has must answer false, nothing renamed; it \
         answered {renamed}"
    );
    served.end();
}

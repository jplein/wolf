//! The sessions smoke: with the app attaching its tabs to session servers, Quit detaches a folder
//! tab from its session, which goes on with its unsaved buffer, and the next launch reattaches
//! the saved tab to it; `:qa!` in it then ends the session and closes the tab
//! (`specs/application-state.md` §5, §8 and §9).
//!
//! Every observable is a socket under the state directory, the app's exit, or a readback the
//! session's Neovim writes about itself. Nothing is OCRed, so no fixture name can satisfy an
//! assertion, and the readback lives under the runtime directory.

use std::os::unix::net::UnixStream;
use std::process::Child;
use std::time::Instant;

use wolf_core::session::{end_session, registry};
use wolf_core::SessionId;
use wolf_gnome::init_lua::INIT_LUA_ENV;

use super::*;

/// What run 1 types into the startup buffer, leaving it modified: a word nothing else on
/// screen or in the project holds.
const SS_MARKER: &str = "sessionkeptqx";

/// The app's state directory, in its cage's runtime directory rather than [`smoke_state_dir`]:
/// there a session socket's path can run past `OPEN_SOCKET_PATH_MAX` under `gates.sh`'s
/// `TMPDIR`, and here [`RUNTIME_DIR_MAX_BYTES`] keeps it within.
const SS_STATE_DIR_NAME: &str = "ss_state";

/// How long the guard waits for each leftover server's answer to its forced end.
const END_ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// How long `cage` may take to exit once its scenario has exited and the guard has ended the
/// servers left: the scenario's own wait for an app's exit.
const CAGE_EXIT_TIMEOUT: Duration = Duration::from_secs(15);

/// How often the test looks for the scenario's exit and for `cage`'s.
const CAGE_POLL: Duration = Duration::from_millis(100);

/// What each of the exit codes in [`SS_EXITS`] and [`SS_LATE_EXITS`] means, for the failure
/// message.
const SS_CODES: &str = "Exit 3: run 1's app died before it was ready for input.\n\
     Exit 4: A1: no socket under the state directory's sessions/ once run 1 was ready, so its \
     folder tab started no session server.\n\
     Exit 5: premise: run 1's readback never held the marker, so the typed keys did not reach \
     the tab's Neovim before the quit.\n\
     Exit 6: A2: run 1's app was still alive after Ctrl+Shift+Q's wait, so the quit asked the \
     tab's Neovim, which refused over its unsaved buffer.\n\
     Exit 7: A3: run 1's app exited non-zero after Ctrl+Shift+Q.\n\
     Exit 8: A4: no socket under sessions/ after run 1's quit, so the quit ended the session \
     rather than detaching from it.\n\
     Exit 9: run 2's app died before it was ready for input.\n\
     Exit 10: A5: run 2's readback was never written, so no Neovim took the `:call writefile`.\n\
     Exit 57: A6: run 2's app was still alive after `:qa!`'s wait, so the ended session did not \
     close its tab.\n\
     Exit 58: A6: run 2's app exited non-zero after `:qa!`.\n\
     Exit 59: premise: a socket was left under sessions/ after `:qa!`, so the ended server did \
     not remove its own; the guard ended it.";

/// The codes of [`SS_EXITS`] that run 1 exits with, before run 2 writes its readback.
const RUN_1_EXITS: std::ops::RangeInclusive<i32> = 3..=8;

/// The scenario of [`quit_detaches_and_launch_reattaches_its_session_under_cage`].
///
/// 1. Run 1: launch, A1, type [`SS_MARKER`] into the startup buffer, read it back, then
///    Ctrl+Shift+Q, A2, A3 and A4.
/// 2. Run 2: relaunch, write `getline(1)` and `&modified` to the readback, then `:qa!` and A6,
///    and the socket's removal.
///
/// Whatever its code, its exit creates `$SS_DONE` through an `EXIT` trap, which
/// [`wait_for_cage`] waits for.
const SS_SCENARIO: &str = r#"
SETTLE=1.0
WAIT_INTERVAL=0.2
# 15 s for an app's exit, the :qa smoke's bound, sized for the parallel suite's load.
EXIT_TRIES=75

# True when a socket lies under the state directory's sessions/.
socket_present() {
    for _s in "$WOLF_STATE_DIR"/sessions/*; do
        [ -S "$_s" ] && return 0
    done
    return 1
}

# Waits for the app to exit, then reaps it. $1 is the code when it outlives the wait, $2 the
# code when it exits non-zero, $3 the moment, for the message.
reap_within() {
    _tries=0
    while kill -0 "$app_pid" 2>/dev/null; do
        if [ "$_tries" -ge "$EXIT_TRIES" ]; then
            echo "wolf-gnome sessions smoke: the app (pid $app_pid) was still alive $3" >&2
            kill "$app_pid" 2>/dev/null || true
            exit "$1"
        fi
        _tries=$((_tries + 1))
        sleep "$WAIT_INTERVAL"
    done
    _rc=0
    wait "$app_pid" || _rc=$?
    if [ "$_rc" -ne 0 ]; then
        echo "wolf-gnome sessions smoke: the app (pid $app_pid) exited $_rc $3, not 0" >&2
        exit "$2"
    fi
    app_pid=
}

# Marks the scenario's exit for the test, which then ends the servers that hold cage open.
trap ': > "$SS_DONE"' EXIT

# --- Run 1 ---------------------------------------------------------------------
"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 3 "wolf-gnome sessions smoke, run 1"
if ! socket_present; then
    echo "wolf-gnome sessions smoke: A1: no socket under $WOLF_STATE_DIR/sessions" >&2
    kill "$app_pid" 2>/dev/null || true
    exit 4
fi

wtype -- "i$SS_MARKER"
wtype -k Escape
sleep "$SETTLE"
wtype -- ":call writefile([getline(1), &modified], '$SS_READ_RUN1')"
wtype -k Return
if ! wait_file_contains "$SS_READ_RUN1" "$SS_MARKER" "run 1's readback"; then
    kill "$app_pid" 2>/dev/null || true
    exit 5
fi

wtype -M ctrl -M shift -k q -m shift -m ctrl
reap_within 6 7 "after Ctrl+Shift+Q"
if ! socket_present; then
    echo "wolf-gnome sessions smoke: A4: no socket under $WOLF_STATE_DIR/sessions after Quit" >&2
    exit 8
fi

# --- Run 2 ---------------------------------------------------------------------
"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 9 "wolf-gnome sessions smoke, run 2"
wtype -- ":call writefile([getline(1), &modified], '$SS_READ_RUN2')"
wtype -k Return
if ! wait_file_contains "$SS_READ_RUN2" "" "run 2's readback"; then
    kill "$app_pid" 2>/dev/null || true
    exit 10
fi

wtype -- ":qa!"
wtype -k Return
reap_within 57 58 "after :qa!"

_tries=0
while socket_present; do
    if [ "$_tries" -ge "$EXIT_TRIES" ]; then
        echo "wolf-gnome sessions smoke: a socket is still under $WOLF_STATE_DIR/sessions" >&2
        exit 59
    fi
    _tries=$((_tries + 1))
    sleep "$WAIT_INTERVAL"
done
exit 0
"#;

/// Ends every session server left running under each of its state directories: once the
/// scenario has exited, through [`wait_for_cage`], and again when dropped, red or green. A server
/// holds `cage`'s primary-client pipe open, so `cage` exits only once every server has
/// (`notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#launching`).
pub(super) struct EndServersOnDrop(pub(super) Vec<PathBuf>);

impl Drop for EndServersOnDrop {
    fn drop(&mut self) {
        self.end_all();
    }
}

impl EndServersOnDrop {
    /// Ends every server listed under the state directories, logging each that did not end.
    fn end_all(&self) {
        for found in self.listed() {
            let ended = UnixStream::connect(&found.socket).and_then(|stream| {
                stream.set_read_timeout(Some(END_ANSWER_TIMEOUT))?;
                Ok(stream)
            });
            match ended.map(|stream| end_session(stream, true)) {
                Ok(Ok(reply)) if reply.ended => {}
                outcome => eprintln!(
                    "sessions smoke: the leftover server at {} did not end: {outcome:?}",
                    found.socket.display()
                ),
            }
        }
    }

    /// Every server listed under the state directories.
    fn listed(&self) -> Vec<registry::Found> {
        self.0.iter().flat_map(|dir| registry::list(dir)).collect()
    }
}

/// The state directory `name` in the cage's runtime directory `runtime_dir`, created, for an app
/// that starts session servers: under [`smoke_state_dir`] a session socket's path can run past
/// `OPEN_SOCKET_PATH_MAX`, as [`SS_STATE_DIR_NAME`]'s doc says. Asserts that one fits under it.
pub(super) fn server_state_dir(smoke: &str, runtime_dir: &Path, name: &str) -> PathBuf {
    let state = runtime_dir.join(name);
    std::fs::create_dir(&state).unwrap_or_else(|e| {
        panic!(
            "{smoke}: failed to create the state directory {}: {e}",
            state.display()
        )
    });
    let probe = registry::socket_path(&state, SessionId::random());
    assert!(
        probe.is_ok(),
        "{smoke}: premise: a session socket under the state directory {} must fit the socket \
         path limit; registry::socket_path answers {probe:?}, so no server could listen. The \
         directory is {name:?} in the cage's runtime directory, so RUNTIME_DIR_MAX_BYTES leaves \
         too little room for it",
        state.display()
    );
    state
}

/// `scenario` run in a subshell, after which the script creates the file the variable `done_env`
/// names, whatever the subshell's code, and exits with that code, for [`wait_for_cage`]. For a
/// scenario other smokes share, whose own `cleanup` trap cannot mark its exit.
pub(super) fn marking_exit(scenario: &str, done_env: &str) -> String {
    format!(
        "_marked_rc=0\n\
         (\n{scenario}\n) || _marked_rc=$?\n\
         : > \"${done_env}\"\n\
         exit \"$_marked_rc\"\n"
    )
}

/// Waits for `cage` and returns its status. Once the scenario has created `done`, it ends the
/// servers left through `servers`, and it kills `cage` and panics when `cage` outlives that by
/// [`CAGE_EXIT_TIMEOUT`].
pub(super) fn wait_for_cage(
    smoke: &str,
    cage: &mut Child,
    done: &Path,
    servers: &EndServersOnDrop,
) -> ExitStatus {
    let mut deadline = None;
    loop {
        if let Some(status) = cage.try_wait().expect("waiting on `cage` failed") {
            return status;
        }
        match deadline {
            None if done.exists() => {
                servers.end_all();
                deadline = Some(Instant::now() + CAGE_EXIT_TIMEOUT);
            }
            Some(limit) if Instant::now() >= limit => {
                let _ = cage.kill();
                let _ = cage.wait();
                let left: Vec<PathBuf> = servers
                    .listed()
                    .into_iter()
                    .map(|found| found.socket)
                    .collect();
                panic!(
                    "{smoke}: `cage` still ran {CAGE_EXIT_TIMEOUT:?} after its scenario exited \
                     and the guard ended the servers left, so a process the scenario started \
                     still holds its primary-client pipe; `cage` was killed. Sockets still \
                     listed: {left:?}"
                );
            }
            _ => {}
        }
        std::thread::sleep(CAGE_POLL);
    }
}

/// **Quit detaches a folder tab from its session, and the next launch reattaches to it.**
///
/// The app runs with `WOLF_INIT_LUA` set to the checkout's `runtime/nvim/init.lua`, which the
/// app and its servers both read, and the `wolf` beside the app starts the servers. Run 1 opens
/// the project's session, leaves its startup buffer modified and quits by Ctrl+Shift+Q, whose
/// subject is the quit, rather than through `quit_app`, which clears every buffer's modified flag
/// first. Run 2 restores the saved tab and reads the startup buffer back from whichever Neovim it
/// shows, then types `:qa!`, which ends the session in its server. Once the scenario exits, the test ends every server left, red or
/// green, before it waits for `cage` ([`wait_for_cage`]).
///
/// Each exit code is in [`SS_CODES`]. Premises, asserted before the cage: the `wolf` command is
/// built beside the app, and a session socket under the state directory fits the socket path
/// limit. That a dev-built `wolf internal-server` starts given `WOLF_STATE_DIR`, `WOLF_NVIM_BIN`
/// and `WOLF_INIT_LUA` is measured by wolf-core's `internal_server` cases. Measured by the green
/// run, with codes of their own: the typed marker reaches the session's Neovim before the quit
/// (5), and an ended server removes its socket (59).
///
/// ## Assertions
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | A1 | a socket under `sessions/` once run 1 is ready | scenario exit |
/// | A2 | run 1's app exits within the wait after Ctrl+Shift+Q | scenario exit |
/// | A3 | run 1's app exits 0 | scenario exit |
/// | A4 | a socket under `sessions/` after run 1's quit | scenario exit |
/// | A5 | run 2's readback holds [`SS_MARKER`] and `1` | readback |
/// | A6 | run 2's app exits 0 within the wait after `:qa!` | scenario exit |
#[test]
fn quit_detaches_and_launch_reattaches_its_session_under_cage() {
    const SMOKE: &str = "quit_detaches_and_launch_reattaches_its_session_under_cage";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");
    // Asserted for its premise: the app's servers start from the `wolf` beside it.
    wolf_command_bin();
    let cwd = make_temp_cwd();
    let state = runtime_dir.join(SS_STATE_DIR_NAME);
    std::fs::create_dir(&state).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: failed to create the state directory {}: {e}",
            state.display()
        )
    });
    let probe = registry::socket_path(&state, SessionId::random());
    assert!(
        probe.is_ok(),
        "{SMOKE}: premise: a session socket under the state directory {} must fit the socket \
         path limit; registry::socket_path answers {probe:?}, so no server could listen. The \
         directory is SS_STATE_DIR_NAME in the cage's runtime directory, so \
         RUNTIME_DIR_MAX_BYTES leaves too little room for it",
        state.display()
    );
    let init_lua = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/nvim/init.lua");
    let init_lua = std::fs::canonicalize(&init_lua).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: the checkout's init.lua {} does not resolve: {e}",
            init_lua.display()
        )
    });

    let rt: &Path = &runtime_dir;
    let read_run1 = rt.join("ss_read_run1.txt");
    let read_run2 = rt.join("ss_read_run2.txt");
    let done = rt.join("ss_done");
    for path in [&read_run1, &read_run2, &done] {
        clear_evidence(path, SMOKE);
    }

    let servers = EndServersOnDrop(vec![state.clone()]);
    let mut cage = cage_command(SS_SCENARIO, &cwd, &runtime_dir)
        // Chained after `cage_command`, so it replaces the helper's: see `SS_STATE_DIR_NAME`.
        .env("WOLF_STATE_DIR", &state)
        .env(INIT_LUA_ENV, &init_lua)
        .env("WOLF_BIN", bin)
        .env("SS_MARKER", SS_MARKER)
        .env("SS_READ_RUN1", &read_run1)
        .env("SS_READ_RUN2", &read_run2)
        .env("SS_DONE", &done)
        .spawn()
        .expect("failed to spawn `cage` for the headless sessions scenario");
    let status = wait_for_cage(SMOKE, &mut cage, &done, &servers);

    assert!(
        !status
            .code()
            .is_some_and(|code| RUN_1_EXITS.contains(&code)),
        "{SMOKE}: run 1 exited with one of its own codes ({status}). The cage log in the runtime \
         dir carries the scenario's own lines.\n{SS_CODES}"
    );

    if read_run2.exists() {
        let readback = read_readback(&read_run2, SMOKE);
        let lines: Vec<&str> = readback.lines().collect();
        eprintln!("{SMOKE} readings: run 2's readback {lines:?}, the marker {SS_MARKER:?}");
        assert_eq!(
            lines,
            [SS_MARKER, "1"],
            "{SMOKE}: A5: run 2's tab must show the session run 1 left, its startup buffer \
             holding the marker and still modified, as (getline(1), &modified). Another first \
             line means run 2 attached to another session or restored the saved tab in a fresh \
             Neovim; the marker with 0 that the buffer was written or its edit discarded"
        );
    }

    assert!(
        !status
            .code()
            .is_some_and(|code| SS_EXITS.contains(&code) || SS_LATE_EXITS.contains(&code)),
        "{SMOKE}: run 2 exited with one of its own codes ({status}). The cage log in the runtime \
         dir carries the scenario's own lines.\n{SS_CODES}"
    );
    assert!(
        status.success(),
        "{SMOKE}: the cage sessions scenario exited {status}, a code of none of its legs, so the \
         harness or the compositor failed; the cage log in the runtime dir says which"
    );
}

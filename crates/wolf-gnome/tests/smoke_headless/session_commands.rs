//! The session-commands smoke (`specs/wolf-command.md` §3): with the app attaching its tabs to
//! session servers, `wolf new-session` starts a session no tab shows, `new-tab --session`
//! attaches a tab to it, `get-session` and `get-tab` report the attachment, `delete-session`
//! refuses while the tab is attached and `--force` ends the session and closes the tab, and
//! `new-window --dir` opens a window on a directory's session.
//!
//! Every observable is a `wolf` run's JSON output and exit status, which the scenario saves under
//! the runtime dir, or the cwd the new window's Neovim reads back, which the scenario checks
//! before it quits. Nothing is OCR'd, so no fixture name can satisfy an assertion. The app and the
//! servers run as `sessions.rs`'s smoke runs them, and every server left is ended once the
//! scenario exits ([`wait_for_cage`]).

use wolf_core::session::registry;
use wolf_core::SessionId;
use wolf_gnome::init_lua::INIT_LUA_ENV;
use wolf_gnome::tab_core::IN_PROCESS_ENV;

use super::open_folder::make_dir;
use super::sessions::{wait_for_cage, EndServersOnDrop};
use super::window_commands::{read_run, Run};
use super::*;
use serde_json::Value;

/// The app's state directory, in its cage's runtime directory, as `sessions.rs`'s
/// `SS_STATE_DIR_NAME` places it, for the reason its doc gives.
const SC_STATE_DIR_NAME: &str = "sc_state";

/// The scenario. `sc_run <leg> <args…>` runs `wolf`, leaving its stdout in `<leg>.json` and its
/// exit status in `<leg>.rc` under `$SC_DIR`, and never exits on a `wolf` failure, so the test
/// reads every leg that ran. `sc_poll <leg> <present|absent> <needle> <args…>` reruns it until
/// its output holds `<needle>`, or exits 0 without it, or `READ_TRIES` run out, keeping the last.
/// `sc_type_until <line> <file> <want> <label>` types `<line>` into the window holding the keys
/// until `<file>` reads exactly `<want>`, leaving the attempt that did in `<file>.tries`, or exits
/// 60 after `TYPE_TRIES`. Whatever its code, its exit creates `$SC_DONE`, which [`wait_for_cage`]
/// waits for.
const SC_SCENARIO: &str = r#"
set -eu

WAIT_INTERVAL=0.2
READ_TRIES=75
SETTLE=1.0
TYPE_TRIES=10
TYPE_FILE_TRIES=10

cleanup() {
    set +e
    if [ -n "${app_pid:-}" ]; then
        kill "$app_pid" 2>/dev/null
        wait "$app_pid" 2>/dev/null
    fi
    : > "$SC_DONE"
}
trap cleanup EXIT INT TERM HUP

sc_run() {
    _sc_leg=$1
    shift
    _sc_rc=0
    "$WOLF_CMD" "$@" > "$SC_DIR/$_sc_leg.json" || _sc_rc=$?
    echo "$_sc_rc" > "$SC_DIR/$_sc_leg.rc"
}

sc_poll() {
    _sc_poll_leg=$1
    _sc_mode=$2
    _sc_needle=$3
    shift 3
    _sc_n=0
    while :; do
        sc_run "$_sc_poll_leg" "$@"
        if [ "$_sc_mode" = present ]; then
            if grep -qF -- "$_sc_needle" "$SC_DIR/$_sc_poll_leg.json"; then
                return 0
            fi
        elif [ "$(cat "$SC_DIR/$_sc_poll_leg.rc")" = 0 ] \
            && ! grep -qF -- "$_sc_needle" "$SC_DIR/$_sc_poll_leg.json"; then
            return 0
        fi
        _sc_n=$((_sc_n + 1))
        if [ "$_sc_n" -ge "$READ_TRIES" ]; then
            return 0
        fi
        sleep "$WAIT_INTERVAL"
    done
}

# sc_field <file> <key>: the string value of a top-level key of a `wolf -o json` output.
sc_field() {
    sed -n 's/^  "'"$2"'": "\([^"]*\)".*/\1/p' "$1"
}

# Escape first clears what an earlier attempt left half-typed.
sc_type_until() {
    _sc_n=0
    while :; do
        _sc_n=$((_sc_n + 1))
        rm -f "$2"
        wtype -k Escape
        wtype -- "$1"
        wtype -k Return
        _sc_t=0
        while [ "$_sc_t" -lt "$TYPE_FILE_TRIES" ] && [ ! -s "$2" ]; do
            _sc_t=$((_sc_t + 1))
            sleep "$WAIT_INTERVAL"
        done
        if [ -s "$2" ] && [ "$(cat "$2")" = "$3" ]; then
            echo "$_sc_n" > "$2.tries"
            return 0
        fi
        if [ "$_sc_n" -ge "$TYPE_TRIES" ]; then
            echo "wolf-gnome session-commands smoke: $4: $2 never read $3; it reads:" >&2
            cat "$2" >&2 2>/dev/null || echo "  (no file)" >&2
            exit 60
        fi
        sleep "$SETTLE"
    done
}

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome session-commands smoke"

sc_run sc1 new-session --dir "$SC_D" -o json
SC_S=$(sc_field "$SC_DIR/sc1.json" session)
sc_run sc2 new-tab --session "$SC_S" -o json
SC_T=$(sc_field "$SC_DIR/sc2.json" tab)
sc_poll sc3 present "\"$SC_T\"" get-session --session "$SC_S" -o json
sc_poll sc4 present "\"session\": \"$SC_S\"" get-tab --tab "$SC_T" -o json
sc_run sc5 delete-session --session "$SC_S" -o json
sc_run sc6 delete-session --session "$SC_S" --force -o json
sc_poll sc7 absent "\"$SC_T\"" list-tabs -o json
sc_run sc8 new-window --dir "$SC_D2" -o json
sc_type_until ":call writefile([getcwd()], '$SC_DIR/sc8.cwd')" "$SC_DIR/sc8.cwd" "$SC_D2" \
    "the new window's Neovim"

quit_app "wolf-gnome session-commands smoke"
exit 0
"#;

/// The string `key` of `run`'s JSON, `""` when it is no string.
fn text(run: &Run, key: &str) -> String {
    run.json[key].as_str().unwrap_or_default().to_owned()
}

/// Asserts each leg the scenario under `dir` reached, in order, stopping at the first it did
/// not reach, whose cause the scenario's exit status gives.
fn assert_legs(smoke: &str, dir: &Path) {
    let run = |leg| read_run(smoke, dir, leg);

    let Some(sc1) = run("sc1") else { return };
    let s = text(&sc1, "session");
    assert!(
        sc1.rc == 0
            && SessionId::parse(&s).is_some()
            && sc1.json.as_object().map(|o| o.len()) == Some(1),
        "{smoke}: SC1: wolf new-session --dir D must exit 0 printing only the new session's ID; \
         it exited {} printing {}",
        sc1.rc,
        sc1.json
    );

    let Some(sc2) = run("sc2") else { return };
    let (window, tab) = (text(&sc2, "window"), text(&sc2, "tab"));
    assert!(
        sc2.rc == 0 && text(&sc2, "session") == s && !window.is_empty() && !tab.is_empty(),
        "{smoke}: SX20a: wolf new-tab --session {s} must exit 0 naming that session, and a window \
         and a tab; it exited {} printing {}. A null session means the front-end answered the \
         tab without the session it attached; exit 1 with refused that the tab did not open",
        sc2.rc,
        sc2.json
    );

    let Some(sc3) = run("sc3") else { return };
    let listed: Vec<String> = sc3.json["tabs"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["id"].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        sc3.rc == 0 && listed.contains(&tab),
        "{smoke}: SC3: wolf get-session --session {s} must list the attached tab {tab} among its \
         tabs; it exited {} printing {}",
        sc3.rc,
        sc3.json
    );

    let Some(sc4) = run("sc4") else { return };
    assert!(
        sc4.rc == 0 && text(&sc4, "session") == s,
        "{smoke}: SC4: wolf get-tab --tab {tab}, polled, must report session {s}; it exited {} \
         printing {}. A null session means the store does not report a folder tab's session",
        sc4.rc,
        sc4.json
    );

    let Some(sc5) = run("sc5") else { return };
    assert!(
        sc5.rc == 1 && sc5.json["error"]["code"] == "refused",
        "{smoke}: SX20d: wolf delete-session --session {s}, with tab {tab} attached, must exit 1 \
         refused; it exited {} printing {}. Exit 0 means the attached tab did not refuse it",
        sc5.rc,
        sc5.json
    );

    let Some(sc6) = run("sc6") else { return };
    assert!(
        sc6.rc == 0 && sc6.json == serde_json::json!({ "session": s }),
        "{smoke}: SC6: wolf delete-session --session {s} --force must exit 0 printing the session; \
         it exited {} printing {}",
        sc6.rc,
        sc6.json
    );

    let Some(sc7) = run("sc7") else { return };
    let still: Vec<&Value> = sc7.json["tabs"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter(|row| row["id"] == tab.as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        sc7.rc == 0 && still.is_empty(),
        "{smoke}: SX20e: once session {s} was force-deleted, wolf list-tabs, polled, must stop \
         listing its tab {tab}; it exited {} printing {}. The tab still listed means the ended \
         session left its tab open",
        sc7.rc,
        sc7.json
    );

    let Some(sc8) = run("sc8") else { return };
    let nulls: Vec<&str> = ["session", "window", "tab"]
        .into_iter()
        .filter(|key| text(&sc8, key).is_empty())
        .collect();
    assert!(
        sc8.rc == 0 && nulls.is_empty(),
        "{smoke}: SC8: wolf new-window --dir D2 must exit 0 naming the attached session, the new \
         window and its tab; it exited {} printing {}, with {nulls:?} not a string",
        sc8.rc,
        sc8.json
    );
}

/// **The session commands start, attach, describe and delete a session the app shows.**
///
/// The app runs as `sessions.rs`'s smoke runs it: `WOLF_IN_PROCESS` removed, `WOLF_INIT_LUA`
/// set to the checkout's `runtime/nvim/init.lua`, and a state directory in the cage's runtime
/// directory. The scenario starts a session in `D` with `new-session`, opens a tab on it with
/// `new-tab --session`, reads it back through `get-session` and `get-tab`, both polled since the
/// tab's attach and its post to the store follow the command's answer, deletes it unforced and
/// then forced, polls `list-tabs` until the tab is gone, and opens a window on `D2` with
/// `new-window --dir`. Then it waits until the new window's Neovim reads its cwd back as `D2`,
/// since keys typed as `new-window` answers may reach no Neovim yet, and quits, and the test ends
/// every server left before it waits for `cage`.
///
/// Premises, asserted before the cage: the `wolf` command is built beside the app, and a session
/// socket under the state directory fits the socket path limit.
///
/// ## Assertions
///
/// | ID | assertion |
/// | --- | --- |
/// | SC1 | `new-session --dir D` exits 0 printing only a session ID `S` |
/// | SX20a | `new-tab --session S` exits 0 with `session` `S` and a window and a tab `T` |
/// | SC3 | `get-session --session S` lists `T` among its tabs |
/// | SC4 | `get-tab --tab T`, polled, reports `session` `S` |
/// | SX20d | `delete-session --session S` exits 1 `refused` while `T` is attached |
/// | SC6 | `delete-session --session S --force` exits 0 printing `S` |
/// | SX20e | `list-tabs`, polled, stops listing `T` |
/// | SC8 | `new-window --dir D2` exits 0 with a session, a window and a tab |
#[test]
fn session_commands_attach_describe_and_delete_under_cage() {
    const SMOKE: &str = "session_commands_attach_describe_and_delete_under_cage";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");
    let wolf = wolf_command_bin();
    let cwd = make_temp_cwd();
    let state = runtime_dir.join(SC_STATE_DIR_NAME);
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
         path limit; registry::socket_path answers {probe:?}",
        state.display()
    );
    let init_lua = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/nvim/init.lua");
    let init_lua = std::fs::canonicalize(&init_lua).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: the checkout's init.lua {} does not resolve: {e}",
            init_lua.display()
        )
    });
    let home = smoke_home(&cwd);
    let d = make_dir(SMOKE, home, "scdelta");
    let d2 = make_dir(SMOKE, home, "scepsilon");

    let dir: &Path = &runtime_dir;
    let done = dir.join("sc_done");
    clear_evidence(&done, SMOKE);
    for leg in ["sc1", "sc2", "sc3", "sc4", "sc5", "sc6", "sc7", "sc8"] {
        clear_evidence(&dir.join(format!("{leg}.rc")), SMOKE);
        clear_evidence(&dir.join(format!("{leg}.json")), SMOKE);
    }
    let cwd_readback = dir.join("sc8.cwd");
    let cwd_tries = dir.join("sc8.cwd.tries");
    clear_evidence(&cwd_readback, SMOKE);
    clear_evidence(&cwd_tries, SMOKE);

    let servers = EndServersOnDrop(state.clone());
    let mut cage = cage_command(SC_SCENARIO, &cwd, &runtime_dir)
        // Chained after `cage_command`, so it replaces the helper's: see `SC_STATE_DIR_NAME`.
        .env("WOLF_STATE_DIR", &state)
        .env_remove(IN_PROCESS_ENV)
        .env(INIT_LUA_ENV, &init_lua)
        .env("WOLF_BIN", bin)
        .env("WOLF_CMD", wolf)
        .env("SC_DIR", dir)
        .env("SC_D", &d)
        .env("SC_D2", &d2)
        .env("SC_DONE", &done)
        .spawn()
        .expect("failed to spawn `cage` for the session-commands scenario");
    let status = wait_for_cage(SMOKE, &mut cage, &done, &servers);

    if let Ok(tries) = std::fs::read_to_string(&cwd_tries) {
        println!(
            "{SMOKE} readings: the new window's Neovim read its cwd back as D2 on attempt {}",
            tries.trim()
        );
    }
    assert_legs(SMOKE, dir);
    assert!(
        status.success(),
        "{SMOKE}: the cage session-commands scenario exited unsuccessfully ({status}), its own \
         code being {SC_EXITS:?}, after every leg it reached passed. Exit 60: keys typed after \
         wolf new-window --dir D2 never reached the new window's Neovim, whose readback of its \
         cwd never read D2; the cage log names the last readback. Exit 11 or 40: the app never \
         became ready. {} The cage log in the runtime dir carries the scenario's own lines.",
        QUIT_APP_EXITS
    );
}

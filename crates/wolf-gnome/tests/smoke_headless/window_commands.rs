//! The `wolf` command's window and tab command smoke (`specs/wolf-command.md` §3): `new-window`,
//! `new-tab`, `close-window`, `close-tab`, `focus-window` and `focus-tab` run from the scenario
//! shell against the app under `cage`, each followed by the `list-` or `get-` command that
//! reports its change.
//!
//! The launch restores one planted window of one tab, whose IDs the test chose, on the launch
//! cwd, so the launch opens no tab of its own for that directory. Every observable is a `wolf`
//! run's JSON output and exit status, which the scenario saves under the runtime dir, a count of
//! the app's Neovims, a readback a Neovim writes, or the app's exit. Nothing is OCR'd, so no
//! fixture name can satisfy an assertion.
//!
//! Keys reach only cage's newest window, and cage has no xdg-activation global, so a raise
//! changes nothing there (`notes/wolf-gnome/present-limitations.md`). No assertion here rests on
//! a raise or on what `focused` reads, which a readings line prints.
//!
//! ## Exit codes
//!
//! | code | meaning |
//! | --- | --- |
//! | `11` | the app died before it was ready for input |
//! | `33` | the Neovim count never reached 2 after WC1's `new-tab` |
//! | `34` | it never reached 3 after WC2's `new-window` |
//! | `35` | it never dropped to 2 after WC8's `close-window` |
//! | `36` | it never dropped to 1 after WC9's `close-tab` |
//! | `37` | the app still ran after WC11 closed its last window |
//! | `38` | the app exited non-zero after WC11 |
//! | `39` | a setup readback typed into window 2 never read as the step needs; the log names it |
//! | `40` | the app never wrote its ready file |

use super::open_folder::{canonical, plant};
use super::recovery::with_nvim_pid_helper;
use super::sessions::EndServersOnDrop;
use super::*;
use serde_json::{json, Value};
use wolf_core::app_state::{Frame, Tab, TabContent};
use wolf_core::session::registry;
use wolf_gnome::window_command::runs_inside;

/// The planted window's size.
const WC_WINDOW_SIZE: (f64, f64) = (900.0, 640.0);

/// The scenario. `wc_run <leg> <args…>` runs `wolf`, leaving its stdout in `<leg>.json` and its
/// exit status in `<leg>.rc` under `$WC_DIR`, and never exits on a `wolf` failure, so the test
/// reads every leg that ran. `wc_type_until <line> <file> <want> <label>` types `<line>` into
/// the window holding the keys until `<file>` reads `<want>`, or exits 39 after `READ_TRIES`.
const WC_SCENARIO: &str = r#"
set -eu

# FILE_TRIES and WAIT_INTERVAL are also `wait_nvim_count`'s budget, since it reads them.
WAIT_INTERVAL=0.2
SETTLE=1.0
FILE_TRIES=100
QUIT_TRIES=75
READ_TRIES=20
READ_FILE_TRIES=25

cleanup() {
    set +e
    if [ -n "${app_pid:-}" ]; then
        kill "$app_pid" 2>/dev/null
        wait "$app_pid" 2>/dev/null
    fi
}
trap cleanup EXIT INT TERM HUP

wc_run() {
    _wc_leg=$1
    shift
    _wc_rc=0
    "$WOLF_CMD" "$@" > "$WC_DIR/$_wc_leg.json" || _wc_rc=$?
    echo "$_wc_rc" > "$WC_DIR/$_wc_leg.rc"
}

# wc_field <file> <key>: the string value of a top-level key of a `wolf -o json` output.
wc_field() {
    sed -n 's/^  "'"$2"'": "\([^"]*\)".*/\1/p' "$1"
}

wc_type_until() {
    _wc_n=0
    while :; do
        rm -f "$2"
        wtype -- "$1"
        wtype -k Return
        _wc_t=0
        while [ "$_wc_t" -lt "$READ_FILE_TRIES" ] && [ ! -s "$2" ]; do
            _wc_t=$((_wc_t + 1))
            sleep "$WAIT_INTERVAL"
        done
        if [ -s "$2" ] && [ "$(cat "$2")" = "$3" ]; then
            return 0
        fi
        _wc_n=$((_wc_n + 1))
        if [ "$_wc_n" -ge "$READ_TRIES" ]; then
            echo "wolf-gnome window-command smoke: $4: $2 never read $3; it reads:" >&2
            cat "$2" >&2 2>/dev/null || echo "  (no file)" >&2
            exit 39
        fi
        sleep "$SETTLE"
    done
}

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome window-command smoke"

# WC1
wc_run wc1 new-tab --window "$WC_W1" -o json
wc_run wc1-list list-tabs --window "$WC_W1" -o json
wc_run wc1-get get-window --window "$WC_W1" -o json
wait_nvim_count 2 33 "after wolf new-tab --window W1"
WC_T2=$(wc_field "$WC_DIR/wc1.json" tab)

# WC2
wc_run wc2 new-window -o json
wc_run wc2-list list-windows -o json
WC_W2=$(wc_field "$WC_DIR/wc2.json" window)
WC_T3=$(wc_field "$WC_DIR/wc2.json" tab)
wc_run wc2-tabs list-tabs --window "$WC_W2" -o json
wait_nvim_count 3 34 "after wolf new-window"

# WC3 to WC5
wc_run wc3 focus-tab --tab "$WC_T1" --no-focus-window -o json
wc_run wc3-get get-window --window "$WC_W1" -o json
wc_run wc4 focus-tab --tab "$WC_T2" -o json
wc_run wc4-get get-window --window "$WC_W1" -o json
_wc_rc=0
XDG_ACTIVATION_TOKEN=wolf-smoke-token "$WOLF_CMD" focus-window --window "$WC_W1" -o json \
    > "$WC_DIR/wc5.json" || _wc_rc=$?
echo "$_wc_rc" > "$WC_DIR/wc5.rc"
wc_run wc5-get get-window --window "$WC_W1" -o json

# Setup M: window 2, the newest, holds the keys; its one tab is modified.
sleep "$SETTLE"
wc_type_until ":call setline(1, 'wc') | call writefile([string(&modified)], '$WC_MODIFIED')" \
    "$WC_MODIFIED" 1 "setup M"

# WC6 and WC7
wc_run wc6 close-tab --tab "$WC_T3" -o json
wc_run wc6-list list-tabs --window "$WC_W2" -o json
wc_run wc7 close-window --window "$WC_W2" -o json
wc_run wc7-list list-windows -o json

# Setup C
wc_type_until ":set nomodified | call writefile([string(&modified)], '$WC_CLEARED')" \
    "$WC_CLEARED" 0 "setup C"

# WC8 to WC10
wc_run wc8 close-window --window "$WC_W2" -o json
wc_run wc8-list list-windows -o json
wait_nvim_count 2 35 "after wolf close-window --window W2"
wc_run wc9 close-tab --tab "$WC_T2" -o json
wc_run wc9-list list-tabs -o json
wait_nvim_count 1 36 "after wolf close-tab --tab T2"
wc_run wc10-tab close-tab --tab "$WC_STRAY_TAB" -o json
wc_run wc10-window focus-window --window "$WC_STRAY_WINDOW" -o json

# WC12: T1's session runs inside the app, and list-sessions lists it once the store writes it.
wc_run wc12-get get-tab --tab "$WC_T1" -o json
WC_S=$(wc_field "$WC_DIR/wc12-get.json" session)
_wc_n=0
while :; do
    wc_run wc12-sessions list-sessions -o json
    if [ -z "$WC_S" ] || grep -q "$WC_S" "$WC_DIR/wc12-sessions.json"; then
        break
    fi
    _wc_n=$((_wc_n + 1))
    if [ "$_wc_n" -ge "$FILE_TRIES" ]; then
        break
    fi
    sleep "$WAIT_INTERVAL"
done
wc_run wc12 new-tab --session "$WC_S" -o json

# WC11
wc_run wc11 close-window --window "$WC_W1" -o json
_wc_n=0
while pid_is_live "$app_pid"; do
    _wc_n=$((_wc_n + 1))
    if [ "$_wc_n" -ge "$QUIT_TRIES" ]; then
        echo "wolf-gnome window-command smoke: the app (pid $app_pid) still runs after" >&2
        echo "  wolf close-window closed its last window." >&2
        exit 37
    fi
    sleep "$WAIT_INTERVAL"
done
rc=0
wait "$app_pid" || rc=$?
app_pid=
if [ "$rc" -ne 0 ]; then
    echo "wolf-gnome window-command smoke: the app exited $rc, not 0." >&2
    exit 38
fi
exit 0
"#;

/// One `wolf` run's evidence: its exit status and the JSON object it printed.
pub(super) struct Run {
    pub(super) leg: &'static str,
    pub(super) rc: i32,
    pub(super) json: Value,
}

/// The run the scenario saved as `<leg>.rc` and `<leg>.json` under `dir`, or `None` when it did
/// not reach the leg.
pub(super) fn read_run(smoke: &str, dir: &Path, leg: &'static str) -> Option<Run> {
    let rc_path = dir.join(format!("{leg}.rc"));
    if !rc_path.exists() {
        return None;
    }
    let raw_rc = read_trimmed(&rc_path, smoke);
    let rc = raw_rc
        .parse()
        .unwrap_or_else(|e| panic!("{smoke}: {leg}.rc reads {raw_rc:?}, not a status: {e}"));
    let raw = read_readback(&dir.join(format!("{leg}.json")), smoke);
    let json = serde_json::from_str(&raw).unwrap_or_else(|e| {
        panic!(
            "{smoke}: {leg}: wolf exited {rc} printing {raw:?}, which is not one JSON object: {e}"
        )
    });
    Some(Run { leg, rc, json })
}

/// Asserts `run` succeeded printing exactly `expected`.
fn assert_done(smoke: &str, run: &Run, expected: &Value, what: &str) {
    assert!(
        run.rc == 0 && &run.json == expected,
        "{smoke}: {} ({what}) must exit 0 printing {expected}; it exited {} printing {}. Exit 2 \
         with not-implemented: the app takes no window command; with unreachable: it took the \
         command and never answered. Exit 1 with refused: it did not carry the command out. \
         Exit 0 with other values: it acted on another window or tab.",
        run.leg,
        run.rc,
        run.json
    );
}

/// Asserts `run` failed with exit 1 and `code`, its message naming `named` when given.
fn assert_failed(smoke: &str, run: &Run, code: &str, named: Option<&str>, what: &str) {
    let got = &run.json["error"]["code"];
    let message = run.json["error"]["message"].as_str().unwrap_or_default();
    assert!(
        run.rc == 1 && got == code && named.is_none_or(|id| message.contains(id)),
        "{smoke}: {} ({what}) must exit 1 with the code {code}{}; it exited {} printing {}. Exit \
         0: the app carried out what it must refuse, or acted on something else.",
        run.leg,
        named.map_or_else(String::new, |id| format!(" and a message naming {id}")),
        run.rc,
        run.json
    );
}

/// The window IDs `list-windows` printed, sorted.
fn listed_windows(smoke: &str, run: &Run) -> Vec<String> {
    assert_eq!(
        run.rc, 0,
        "{smoke}: {} (list-windows) must exit 0; it exited {} printing {}.",
        run.leg, run.rc, run.json
    );
    let mut ids: Vec<String> = run.json["windows"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["id"].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids
}

/// `ids`, sorted, for comparing against [`listed_windows`].
fn sorted(ids: &[&wolf_core::WindowId]) -> Vec<String> {
    let mut ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
    ids.sort();
    ids
}

/// The `get-window` output of `window` holding `tabs` in order, the `active` one active, its
/// `frontmost` and `focused` taken from `run`, which cage decides.
fn window_with(run: &Run, window: &str, tabs: &[&str], active: &str) -> Value {
    let rows: Vec<Value> = tabs
        .iter()
        .map(|tab| json!({ "id": tab, "active": *tab == active }))
        .collect();
    json!({
        "id": window,
        "frontmost": run.json["frontmost"],
        "focused": run.json["focused"],
        "tabs": rows,
    })
}

/// **`new-window`, `new-tab`, `close-window`, `close-tab`, `focus-window` and `focus-tab` carry
/// out their command and answer once the change is recorded.**
///
/// The launch restores the planted window `W1` holding tab `T1`. The scenario opens `T2` in
/// `W1` and a window `W2` with tab `T3`, selects `T1` then `T2`, and focuses `W1` with an
/// activation token. Typed into `W2`, the newest window, which holds the keys, a line modifies
/// `T3`, so closing `T3` and `W2` is refused; a second line clears it, and `W2` closes. Then
/// `T2` closes, two stray IDs are not found, `new-tab --session` of `T1`'s session, whose server
/// runs inside the app, is refused, and closing `W1` ends the app.
///
/// Premises: keys reach cage's newest window and pass back when it closes, which
/// `close_window.rs`'s Quit smoke measures. Before WC3, `W1`'s `get-window` must show `T2`
/// active, which `new-tab` selects, or WC3's selection of `T1` would show nothing. WC12's,
/// read from the code and unmeasured: `cage_command` removes `WOLF_INIT_LUA`, so `T1`'s session
/// runs inside the app, `get-tab` reports that session, and the store writes its row, so
/// `list-sessions` lists it saved.
///
/// ## Assertions
///
/// | ID | assertion |
/// | --- | --- |
/// | WC1 | `new-tab --window W1` exits 0 with `W1` and a new `T2`; `list-tabs` of `W1` is `[T1, T2]` at once |
/// | WC2 | `new-window` exits 0 with a new `W2` and `T3`; `list-windows` is `W1` and `W2`, and `list-tabs` of `W2` is `[T3]`, at once |
/// | WC3 | `focus-tab --tab T1 --no-focus-window` exits 0 with `W1`, `T1`; `get-window` shows `T1` alone active |
/// | WC4 | `focus-tab --tab T2` exits 0 with `W1`, `T2`; `get-window` shows `T2` alone active |
/// | WC5 | `focus-window --window W1` with an activation token exits 0 with `W1` |
/// | WC6 | `close-tab --tab T3`, modified, exits 1 `refused`; `list-tabs` of `W2` is `[T3]` |
/// | WC7 | `close-window --window W2`, modified, exits 1 `refused`; `W2` is still listed |
/// | WC8 | `close-window --window W2`, clean, exits 0 with `W2`; `list-windows` is `W1` alone at once |
/// | WC9 | `close-tab --tab T2` exits 0 with `W1`, `T2`; `list-tabs` is `[T1]` at once |
/// | WC10 | `close-tab` and `focus-window` of stray IDs exit 1 `not-found`, naming the ID |
/// | WC12 | `get-tab --tab T1` exits 0 with a session `S`, which `list-sessions` lists saved; `new-tab --session S` exits 1 `refused` with `runs_inside(S)`'s message; after the scenario no server runs `S` |
/// | WC11 | `close-window --window W1` exits 0 with `W1`, and the app then exits 0 |
#[test]
fn wolf_window_commands_open_close_and_focus_under_cage() {
    const SMOKE: &str = "wolf_window_commands_open_close_and_focus_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let directory = canonical(SMOKE, &cwd);
    let (w1, t1) = (wolf_core::WindowId::random(), wolf_core::TabId::random());
    let (stray_window, stray_tab) = (wolf_core::WindowId::random(), wolf_core::TabId::random());
    let window = Window {
        id: w1,
        frame: Frame {
            x: None,
            y: None,
            width: WC_WINDOW_SIZE.0,
            height: WC_WINDOW_SIZE.1,
        },
        active_tab: 0,
        minimized: false,
        tabs: vec![Tab {
            id: t1,
            directory,
            content: TabContent::default(),
        }],
    };
    let state = smoke_state_dir(&cwd);
    let _ends = EndServersOnDrop(vec![state.clone()]);
    let socket = wolf_core::open_socket_path(&state);
    assert!(
        socket.is_ok(),
        "{SMOKE}: premise: the app's socket in {} must fit the socket path limit, or no wolf \
         command reaches the app: {socket:?}. Point TMPDIR somewhere shorter.",
        state.display()
    );
    plant(
        SMOKE,
        &state,
        &[WindowState {
            windows: vec![window],
        }],
    );

    let dir: &Path = &runtime_dir;
    let modified = dir.join("wc_modified.txt");
    let cleared = dir.join("wc_cleared.txt");
    clear_evidence(&modified, SMOKE);
    clear_evidence(&cleared, SMOKE);
    let scenario = with_nvim_pid_helper(WC_SCENARIO);
    let status = cage_command(&scenario, &cwd, &runtime_dir)
        .env("WOLF_BIN", env!("CARGO_BIN_EXE_wolf-gnome"))
        .env("WOLF_CMD", wolf_command_bin())
        .env("WC_DIR", dir)
        .env("WC_W1", w1.to_string())
        .env("WC_T1", t1.to_string())
        .env("WC_STRAY_WINDOW", stray_window.to_string())
        .env("WC_STRAY_TAB", stray_tab.to_string())
        .env("WC_MODIFIED", &modified)
        .env("WC_CLEARED", &cleared)
        .status()
        .expect("failed to spawn `cage` for the window-command scenario");

    let served = read_run(SMOKE, dir, "wc12-get")
        .and_then(|get| {
            get.json["session"]
                .as_str()
                .and_then(wolf_core::SessionId::parse)
        })
        .filter(|&session| registry::running(&state, session));
    assert_legs(SMOKE, dir, w1, t1, stray_window, stray_tab);
    assert!(
        served.is_none(),
        "{SMOKE}: WC12: after the scenario a server answers on the socket of T1's session \
         {served:?} under the app's state dir {}; the session ran inside the app, which ended \
         with it, so the server is one the scenario started.",
        state.display()
    );
    assert!(
        status.success(),
        "{SMOKE}: the cage window-command scenario exited unsuccessfully ({status}), its own \
         codes being {WC_EXITS:?}, after every leg it reached passed. Exit 33 or 34: a new- \
         command opened no tab, or more than one. Exit 35 or 36: a close- command left a Neovim \
         running. Exit 37: the app outlived its last window; 38: it then exited non-zero. Exit \
         39: a typed setup line never read back, so the keys reached no Neovim. Exit 11 or 40: \
         the app never became ready. The cage log in the runtime dir carries the scenario's own \
         lines."
    );
}

/// Asserts each leg the scenario under `dir` reached, in order, stopping at the first it did
/// not reach, whose cause the scenario's exit status gives.
fn assert_legs(
    smoke: &str,
    dir: &Path,
    w1: wolf_core::WindowId,
    t1: wolf_core::TabId,
    stray_window: wolf_core::WindowId,
    stray_tab: wolf_core::TabId,
) {
    let run = |leg| read_run(smoke, dir, leg);
    let (w1s, t1s) = (w1.to_string(), t1.to_string());
    let mut focused = Vec::new();
    let mut reading = |run: &Run| focused.push(format!("{} {}", run.leg, run.json["focused"]));

    let Some(wc1) = run("wc1") else { return };
    let t2s = wc1.json["tab"].as_str().unwrap_or_default().to_owned();
    let t2 = wolf_core::TabId::parse(&t2s);
    assert!(
        wc1.rc == 0 && t2.is_some_and(|t2| t2 != t1),
        "{smoke}: WC1: wolf new-tab --window W1 must exit 0 naming a new tab, not T1 {t1}; it \
         exited {} printing {}. Exit 2 with not-implemented: the app takes no window command.",
        wc1.rc,
        wc1.json
    );
    let expected = json!({ "session": null, "window": w1s, "tab": t2s });
    assert_done(smoke, &wc1, &expected, "new-tab --window W1");
    let Some(list) = run("wc1-list") else { return };
    let expected = json!({ "tabs": [{ "id": t1s }, { "id": t2s }] });
    assert_done(
        smoke,
        &list,
        &expected,
        "list-tabs of W1 right after new-tab",
    );
    let Some(get) = run("wc1-get") else { return };
    reading(&get);
    assert_done(
        smoke,
        &get,
        &window_with(&get, &w1s, &[&t1s, &t2s], &t2s),
        "premise: get-window W1 after new-tab, which selects T2",
    );

    let Some(wc2) = run("wc2") else { return };
    let w2s = wc2.json["window"].as_str().unwrap_or_default().to_owned();
    let t3s = wc2.json["tab"].as_str().unwrap_or_default().to_owned();
    let w2 = wolf_core::WindowId::parse(&w2s);
    let t3 = wolf_core::TabId::parse(&t3s);
    assert!(
        wc2.rc == 0 && w2.is_some_and(|w2| w2 != w1) && t3.is_some_and(|t3| t3 != t1 && t3s != t2s),
        "{smoke}: WC2: wolf new-window must exit 0 naming a new window and tab, neither W1 {w1}, \
         T1 {t1} nor T2 {t2s}; it exited {} printing {}.",
        wc2.rc,
        wc2.json
    );
    let expected = json!({ "session": null, "window": w2s, "tab": t3s });
    assert_done(smoke, &wc2, &expected, "new-window");
    let Some(list) = run("wc2-list") else { return };
    let w2 = w2.expect("asserted above");
    assert_eq!(
        listed_windows(smoke, &list),
        sorted(&[&w1, &w2]),
        "{smoke}: WC2: list-windows right after new-window must list W1 {w1} and W2 {w2}, in any \
         order; it printed {}.",
        list.json
    );
    let Some(tabs) = run("wc2-tabs") else { return };
    let expected = json!({ "tabs": [{ "id": t3s }] });
    assert_done(
        smoke,
        &tabs,
        &expected,
        "list-tabs of W2 right after new-window",
    );

    let Some(wc3) = run("wc3") else { return };
    let expected = json!({ "window": w1s, "tab": t1s });
    assert_done(smoke, &wc3, &expected, "focus-tab T1 --no-focus-window");
    let Some(get) = run("wc3-get") else { return };
    reading(&get);
    assert_done(
        smoke,
        &get,
        &window_with(&get, &w1s, &[&t1s, &t2s], &t1s),
        "WC3: get-window W1 after focus-tab T1, which must leave T1 alone active",
    );

    let Some(wc4) = run("wc4") else { return };
    let expected = json!({ "window": w1s, "tab": t2s });
    assert_done(smoke, &wc4, &expected, "focus-tab T2");
    let Some(get) = run("wc4-get") else { return };
    reading(&get);
    assert_done(
        smoke,
        &get,
        &window_with(&get, &w1s, &[&t1s, &t2s], &t2s),
        "WC4: get-window W1 after focus-tab T2, which must leave T2 alone active",
    );

    let Some(wc5) = run("wc5") else { return };
    let expected = json!({ "window": w1s });
    assert_done(
        smoke,
        &wc5,
        &expected,
        "focus-window W1 with an activation token",
    );
    let Some(get) = run("wc5-get") else { return };
    reading(&get);
    eprintln!(
        "{smoke} readings: get-window W1's focused, which cage decides: {}",
        focused.join("; ")
    );

    let Some(wc6) = run("wc6") else { return };
    assert_failed(smoke, &wc6, "refused", None, "close-tab T3, modified");
    let Some(list) = run("wc6-list") else { return };
    let expected = json!({ "tabs": [{ "id": t3s }] });
    assert_done(
        smoke,
        &list,
        &expected,
        "list-tabs of W2 after a refused close-tab",
    );

    let Some(wc7) = run("wc7") else { return };
    assert_failed(smoke, &wc7, "refused", None, "close-window W2, modified");
    let Some(list) = run("wc7-list") else { return };
    assert_eq!(
        listed_windows(smoke, &list),
        sorted(&[&w1, &w2]),
        "{smoke}: WC7: list-windows after a refused close-window must still list W1 {w1} and W2 \
         {w2}; it printed {}.",
        list.json
    );

    let Some(wc8) = run("wc8") else { return };
    let expected = json!({ "window": w2s });
    assert_done(smoke, &wc8, &expected, "close-window W2, clean");
    let Some(list) = run("wc8-list") else { return };
    assert_eq!(
        listed_windows(smoke, &list),
        sorted(&[&w1]),
        "{smoke}: WC8: list-windows right after close-window W2 must list W1 {w1} alone; it \
         printed {}.",
        list.json
    );

    let Some(wc9) = run("wc9") else { return };
    let expected = json!({ "window": w1s, "tab": t2s });
    assert_done(
        smoke,
        &wc9,
        &expected,
        "close-tab T2, whose Neovim closes it later",
    );
    let Some(list) = run("wc9-list") else { return };
    let expected = json!({ "tabs": [{ "id": t1s }] });
    assert_done(
        smoke,
        &list,
        &expected,
        "list-tabs right after close-tab T2",
    );

    let stray_tab = stray_tab.to_string();
    let stray_window = stray_window.to_string();
    let Some(wc10) = run("wc10-tab") else { return };
    assert_failed(
        smoke,
        &wc10,
        "not-found",
        Some(&stray_tab),
        "close-tab of a stray tab",
    );
    let Some(wc10) = run("wc10-window") else {
        return;
    };
    assert_failed(
        smoke,
        &wc10,
        "not-found",
        Some(&stray_window),
        "focus-window of a stray window",
    );

    let Some(get) = run("wc12-get") else { return };
    let ss = get.json["session"].as_str().unwrap_or_default().to_owned();
    let session = wolf_core::SessionId::parse(&ss);
    assert!(
        get.rc == 0 && get.json["id"] == t1s.as_str() && session.is_some(),
        "{smoke}: WC12: premise: get-tab --tab T1 {t1} must exit 0 naming T1 and a session, its \
         folder tab's, which runs inside the app; it exited {} printing {}. A null session is \
         the premise failing.",
        get.rc,
        get.json
    );
    let Some(sessions) = run("wc12-sessions") else {
        return;
    };
    let rows = sessions.json["sessions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let row = rows.iter().find(|row| row["id"] == ss.as_str());
    assert!(
        sessions.rc == 0 && row.is_some_and(|row| row["running"] == false),
        "{smoke}: WC12: premise: list-sessions must list T1's session {ss} saved, its row being \
         the app's store's; it exited {} printing {}. No row is the premise failing; running true \
         means a server process answers as the session.",
        sessions.rc,
        sessions.json
    );
    let Some(wc12) = run("wc12") else { return };
    let expected = runs_inside(session.expect("asserted above"));
    assert!(
        wc12.rc == 1
            && wc12.json["error"]["code"] == "refused"
            && wc12.json["error"]["message"] == expected.as_str(),
        "{smoke}: WC12: new-tab --session {ss}, which runs inside the app, must exit 1 refused \
         with the message {expected:?}; it exited {} printing {}. Exit 0: a tab attached to the \
         session. Exit 1 refused with another message: the refusal is not the one for a session \
         run inside the app. Exit 1 not-found: the session was not found.",
        wc12.rc,
        wc12.json
    );

    let Some(wc11) = run("wc11") else { return };
    let expected = json!({ "window": w1s });
    assert_done(smoke, &wc11, &expected, "close-window W1, the last window");
}

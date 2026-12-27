//! Real-Neovim tests of the `wolf` command's session commands and of a file opened in a session's
//! terminal, against `specs/wolf-command.md` §3, §4 and §5 and `specs/cli-and-file-open.md` §5:
//! `list-sessions`, `new-session`, `get-session` and `delete-session` answered by `wolf` itself
//! from real session servers and the saved state, with no application; `delete-session` refusing
//! on an attached tab, an unsaved buffer and a running program, and `--force` ending the session;
//! `wolf FILE` and `wolf --wait FILE` run with a session's `WOLF_SESSION_ID` reaching that
//! session's server and not the application; and `new-tab --session` of a saved session sending
//! the command without starting the session, which the front-end starts.
//!
//! Every case enters the base its binary entered once ([`enter_server_base`]) and works under a
//! state dir of its own, relative to it. Each `wolf` is a copy of the built binary in the base
//! ([`wolf_copy`]), so no `wolf-gnome` sits beside it to launch, and runs in the base with that
//! state dir, the harness's Neovim and `init.lua`, and no `WOLF_SESSION_ID` unless the case sets
//! one ([`wolf_command`]). A server a case starts itself is a `--foreground` child,
//! a [`ServerChild`]; every daemon `wolf` starts is ended by the case's [`EndsSessions`], which
//! also runs on a panic.
//!
//! ## Premises about the components
//!
//! - Typing into the startup buffer leaves it modified and unsaved, and a terminal makes no buffer
//!   unsaved, as `session_client.rs` measures.
//! - While `sleep` runs in the foreground of a terminal's interactive `/bin/sh`, the server names
//!   it `sleep`, the basename of the path the shell executed, as `session_client.rs` measures for
//!   the count of programs.
//! - A terminal's shell inherits its server's environment, and with it the relative
//!   `WOLF_STATE_DIR`, so a line it runs enters the base before it runs `wolf`: the shell starts
//!   in the session's directory.
//! - `:q` on a pane that is not the tab's last closes that pane and the waited buffer's last
//!   window, which ends the wait with status 0 (`specs/cli-and-file-open.md` §6). The cases that
//!   wait split the window first, since `:q` on a server's last pane detaches instead
//!   (`session_attach.rs`).

mod common;

use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use common::{
    enter_server_base, ex_command, frame_text, hermetic_state_dir, insert_text, interactive_sh,
    internal_server, link_wolf_copy, open_session, poll_until, require_nvim_bin, run_line,
    server_cwd, server_init_lua, server_state_dir, settle_for, sh_script, wait_for_text,
    wait_running, wake_channel, FlushWaiter, ServerChild, FLUSH_TIMEOUT, POLL_INTERVAL,
    SERVER_START_WAIT,
};
use serde_json::{json, Map, Value};
use wolf_core::app_state::{Node, Pane, Tab, TabContent};
use wolf_core::session::protocol::PROTOCOL_VERSION;
use wolf_core::session::{end_session, registry, SessionStore};
use wolf_core::{
    ClientOptions, CoreApi, OpenListener, PreviewTheme, Queued, SessionClient, SessionId, TabId,
    TerminalTarget, WakeFn, WindowCommand, WindowId,
};

/// How long one `wolf` run may take before it is killed and the case fails: past a server's
/// start, which `new-session` and a saved `--session` wait for.
const RUN_WAIT: Duration = Duration::from_secs(60);

/// How long a waiting `wolf` must still run after its file opened, before the case ends the wait.
const WAIT_SETTLE: Duration = Duration::from_millis(1000);

/// Text typed into a buffer to leave it unsaved; nothing else on screen holds it.
const UNSAVED: &str = "QXUNSAVEDQX";

/// The marker a terminal's shell prints after its `WOLF_SESSION_ID`.
const SID_DONE: &str = "|sid-done";

/// The marker before the status of the `wolf` a terminal's shell ran.
const WOLF_EXIT: &str = "wolf-exit=";

/// The copy of the built `wolf` at `bin/wolf` in the base, linked once per binary.
fn wolf_copy() -> PathBuf {
    static COPY: OnceLock<PathBuf> = OnceLock::new();
    COPY.get_or_init(|| {
        let copy = enter_server_base().join("bin").join("wolf");
        link_wolf_copy(&copy);
        copy
    })
    .clone()
}

/// `wolf args` in the base, with `WOLF_STATE_DIR` set to `state`, `WOLF_NVIM_BIN` and
/// `WOLF_INIT_LUA` to the harness's, no `XDG_ACTIVATION_TOKEN`, and `WOLF_SESSION_ID` set to
/// `session` when given and removed otherwise.
fn wolf_command(state: &Path, args: &[&str], session: Option<SessionId>) -> Command {
    let mut cmd = Command::new(wolf_copy());
    cmd.args(args)
        .current_dir(enter_server_base())
        .env("WOLF_STATE_DIR", state)
        .env("WOLF_NVIM_BIN", require_nvim_bin())
        .env("WOLF_INIT_LUA", server_init_lua())
        .env_remove("WOLF_SESSION_ID")
        .env_remove("XDG_ACTIVATION_TOKEN");
    if let Some(session) = session {
        cmd.env("WOLF_SESSION_ID", session.to_string());
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

/// Starts `wolf args` as [`wolf_command`] makes it.
fn spawn_wolf(state: &Path, args: &[&str], session: Option<SessionId>) -> Child {
    wolf_command(state, args, session)
        .spawn()
        .unwrap_or_else(|e| panic!("failed to spawn wolf {args:?}: {e}"))
}

/// Runs `wolf args` as [`wolf_command`] makes it to its end.
fn run_wolf(state: &Path, args: &[&str], session: Option<SessionId>) -> Output {
    wait_to_end(spawn_wolf(state, args, session), &format!("wolf {args:?}"))
}

/// Waits for `child` and collects its output, killing it and failing after [`RUN_WAIT`].
fn wait_to_end(mut child: Child, what: &str) -> Output {
    let deadline = Instant::now() + RUN_WAIT;
    while child.try_wait().expect("try_wait failed").is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let out = child
                .wait_with_output()
                .expect("failed to collect the output");
            panic!(
                "{what} was still running after {RUN_WAIT:?}, so it hangs on a reply; stderr:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    child
        .wait_with_output()
        .expect("failed to collect the output")
}

/// Stdout of `out`, parsed whole as one JSON object, after asserting `out` exited `code`.
fn json_exit(out: &Output, code: i32, what: &str) -> Map<String, Value> {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(code),
        "{what} must exit {code}; it exited {:?} (None is a signal, 101 a panic, 2 a usage error \
         or an unreachable Wolf or server). stdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );
    match serde_json::from_str::<Value>(&stdout) {
        Ok(Value::Object(object)) => object,
        other => panic!(
            "{what} must print one JSON object on stdout; it printed {stdout:?}, which parses as \
             {other:?}. stderr:\n{stderr}"
        ),
    }
}

/// Asserts `out` exited `code` and printed exactly `expected`.
fn assert_json(out: &Output, code: i32, expected: &Value, what: &str) {
    let object = Value::Object(json_exit(out, code, what));
    assert_eq!(
        &object, expected,
        "{what} must print exactly {expected}; it printed {object}. A missing or extra key breaks \
         the command's JSON contract."
    );
}

/// Asserts `out` is a JSON failure of `code`, exiting `status`, whose `error` holds exactly
/// `code` and a non-empty `message`.
fn assert_json_failure(out: &Output, code: &str, status: i32, what: &str) {
    let object = json_exit(out, status, &format!("{what}, a {code} failure,"));
    let error = object.get("error").and_then(Value::as_object);
    let keys: Option<Vec<&str>> = error.map(|e| e.keys().map(String::as_str).collect());
    assert!(
        object.len() == 1
            && error.is_some_and(|e| {
                e.len() == 2
                    && e.get("code") == Some(&Value::from(code))
                    && e.get("message")
                        .and_then(Value::as_str)
                        .is_some_and(|m| !m.is_empty())
            }),
        "{what} must print {{\"error\": {{\"code\": {code:?}, \"message\": <non-empty>}}}} and no \
         other key; it printed {object:?}, whose error holds the keys {keys:?}"
    );
}

/// The refusal `delete-session` printed: asserts `out` exited 1 with an `error` whose `code` is
/// `refused`, with a non-empty `message` and exactly the keys `specs/wolf-command.md` §4 lists,
/// and returns that object.
fn refusal(out: &Output, what: &str) -> Map<String, Value> {
    let object = json_exit(out, 1, &format!("{what}, a refusal,"));
    let error = object
        .get("error")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| panic!("{what} must print an error object; it printed {object:?}"));
    let mut keys: Vec<&str> = error.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        (object.len(), keys),
        (
            1,
            vec!["code", "message", "programs", "tabs", "unsaved", "waiting"]
        ),
        "{what} must print only `error`, holding code, message, tabs, unsaved, waiting and \
         programs, as (keys beside error plus one, error's keys); it printed {object:?}"
    );
    assert_eq!(
        error["code"],
        Value::from("refused"),
        "{what} must be refused; its error is {error:?}"
    );
    assert!(
        error["message"].as_str().is_some_and(|m| !m.is_empty()),
        "{what}'s refusal must carry a non-empty message; its error is {error:?}"
    );
    error
}

/// This machine's name, as a client's hello carries it.
fn host() -> String {
    ClientOptions::default().machine
}

/// Force-ends, on drop, every session a server runs under `state`. When its case panics, it first
/// waits up to [`SERVER_START_WAIT`] for each of `sessions` to accept a connect, and force-ends
/// each that does, since a server still starting is in no listing.
struct EndsSessions {
    state: PathBuf,
    sessions: Vec<SessionId>,
}

impl EndsSessions {
    fn new(state: &Path) -> EndsSessions {
        EndsSessions {
            state: state.to_path_buf(),
            sessions: Vec::new(),
        }
    }
}

impl Drop for EndsSessions {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let deadline = Instant::now() + SERVER_START_WAIT;
            for &session in &self.sessions {
                loop {
                    if let Ok(stream) = registry::connect(&self.state, session) {
                        let _ = end_session(stream, true);
                        break;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(POLL_INTERVAL);
                }
            }
        }
        for found in registry::list(&self.state) {
            if let Ok(stream) = registry::connect(&self.state, found.hello.session) {
                let _ = end_session(stream, true);
            }
        }
    }
}

/// A foreground server of `session`, or a fresh one, in `dir` under `state`.
fn start_server(state: &Path, dir: &Path, session: Option<SessionId>) -> ServerChild {
    ServerChild::start(internal_server(&wolf_copy(), state, dir, session), state)
}

/// A client of `server` showing the session in `tab`, once its replica holds the first flush and
/// the server lists it.
fn client_with_tab(server: &ServerChild, tab: TabId) -> (SessionClient, FlushWaiter) {
    hermetic_state_dir();
    let (wake, waiter) = wake_channel();
    let client = SessionClient::connect(
        server.connect(),
        wake,
        ClientOptions {
            tab: Some(tab),
            ..ClientOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("SessionClient::connect with tab {tab} failed: {e:?}"));
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    poll_until(
        &waiter,
        &format!("premise: the server to list the client of tab {tab}"),
        || server.identify().clients,
        |clients| clients.iter().any(|c| c.tab == Some(tab)),
    );
    (client, waiter)
}

/// Types [`UNSAVED`] into `client`'s current buffer and waits for it on row 0.
fn leave_unsaved(client: &SessionClient, waiter: &FlushWaiter) {
    insert_text(client, waiter, UNSAVED);
    poll_until(
        waiter,
        &format!("premise: the typed {UNSAVED} to show on row 0"),
        || client.read_snapshot().active_grid().row_text(0),
        |row| row.contains(UNSAVED),
    );
}

/// Detaches `client` and waits until `server` lists no client.
fn detach(client: SessionClient, server: &ServerChild) {
    client.detach();
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let clients = server.identify().clients;
        if clients.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "premise: a detached client must leave the server's list within {FLUSH_TIMEOUT:?}; \
             it lists {clients:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Writes a saved row for a fresh session in `dir` under `state`, a lone edit pane on a file of
/// `dir`, as a server that was killed leaves it, and returns the session.
fn saved_session(state: &Path, dir: &Path) -> SessionId {
    let file = dir.join("saved.md");
    std::fs::write(&file, "# saved\n").expect("failed to write saved.md");
    let directory = dir.to_string_lossy().into_owned();
    let tab = Tab {
        id: TabId::random(),
        directory: directory.clone(),
        content: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: file.to_string_lossy().into_owned(),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            })),
            ..TabContent::default()
        },
    };
    let session = SessionId::random();
    assert!(
        SessionStore::open(state).write(session, &directory, &tab),
        "premise: session {session}'s saved row must be written"
    );
    session
}

/// SX7. `list-sessions` lists a running session and a saved one, each row exactly `id`, `dir` and
/// `running`.
#[test]
fn list_sessions_lists_running_and_saved_sessions() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let (running_dir, saved_dir) = (server_cwd(), server_cwd());
    let server = start_server(&state, &running_dir, None);
    let running = server.session();
    let saved = saved_session(&state, &saved_dir);

    let out = run_wolf(&state, &["list-sessions", "-o", "json"], None);
    let object = json_exit(&out, 0, "wolf list-sessions -o json");
    let rows = object
        .get("sessions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("list-sessions must print a `sessions` array; it printed {object:?}")
        });
    assert_eq!(
        object.len(),
        1,
        "list-sessions must print only `sessions`; it printed {object:?}"
    );
    let row_of = |id: SessionId| rows.iter().find(|row| row["id"] == id.to_string());
    let want_running = json!({
        "id": running.to_string(),
        "dir": running_dir.to_string_lossy(),
        "running": true,
    });
    let want_saved = json!({
        "id": saved.to_string(),
        "dir": saved_dir.to_string_lossy(),
        "running": false,
    });
    assert_eq!(
        (row_of(running), row_of(saved)),
        (Some(&want_running), Some(&want_saved)),
        "list-sessions must list the running session and the saved one, as (running row, saved \
         row), each exactly id, dir and running; None means the session is missing. It printed \
         {rows:?}"
    );
    server.end();
}

/// SX8a. `new-session --dir D` starts a server of a new session in `D`, canonical, and prints its
/// ID; in text it prints the ID alone.
#[test]
fn new_session_starts_a_server_in_its_directory() {
    enter_server_base();
    let state = server_state_dir();
    let mut ends = EndsSessions::new(&state);
    let dir = server_cwd();
    let dir_text = dir.to_string_lossy().into_owned();

    let out = run_wolf(
        &state,
        &["new-session", "--dir", &dir_text, "-o", "json"],
        None,
    );
    let object = json_exit(&out, 0, "wolf new-session --dir D -o json");
    let session = object
        .get("session")
        .and_then(Value::as_str)
        .and_then(SessionId::parse)
        .unwrap_or_else(|| {
            panic!("new-session must print the new session's ID; it printed {object:?}")
        });
    ends.sessions.push(session);
    assert_eq!(
        object.len(),
        1,
        "new-session must print only `session`; it printed {object:?}"
    );
    let listed: Vec<(SessionId, String)> = registry::list(&state)
        .into_iter()
        .map(|found| (found.hello.session, found.hello.dir))
        .collect();
    assert!(
        listed.contains(&(session, dir_text.clone())),
        "a server must answer as the printed session {session} in {dir_text}; the registry lists \
         {listed:?} as (session, dir). Another session there means the printed ID is not the \
         server's"
    );

    let other = server_cwd();
    let out = run_wolf(
        &state,
        &["new-session", "--dir", &other.to_string_lossy()],
        None,
    );
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let lines: Vec<&str> = stdout.lines().collect();
    if let Some(id) = lines.first().and_then(|line| SessionId::parse(line)) {
        ends.sessions.push(id);
    }
    assert!(
        out.status.success() && lines.len() == 1 && SessionId::parse(lines[0]).is_some(),
        "wolf new-session --dir D2 in text must exit 0 and print one line, the new session's ID; \
         it exited {:?} and printed {stdout:?}. stderr:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}

/// SX9 and SX4b. `get-session` of a running session prints its directory, that it runs, its
/// server's protocol version, a clean Neovim's `unsaved` false, no programs, and an attached client
/// by its tab and machine.
#[test]
fn get_session_describes_a_running_session() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let dir = server_cwd();
    let server = start_server(&state, &dir, None);
    let session = server.session();
    let tab = TabId::random();
    let (client, _waiter) = client_with_tab(&server, tab);

    let id = session.to_string();
    let out = run_wolf(
        &state,
        &["get-session", "--session", &id, "-o", "json"],
        None,
    );
    assert_json(
        &out,
        0,
        &json!({
            "id": id,
            "dir": dir.to_string_lossy(),
            "running": true,
            "protocol": PROTOCOL_VERSION,
            "unsaved": false,
            "programs": [],
            "tabs": [{ "id": tab.to_string(), "remote": false, "machine": host() }],
        }),
        "wolf get-session of a running session with a clean buffer and a client of this machine \
         in a tab",
    );
    drop(client);
    server.end();
}

/// SX4a. `get-session` reports `unsaved` true for a session whose Neovim holds a modified buffer.
#[test]
fn get_session_reports_an_unsaved_buffer() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let server = start_server(&state, &server_cwd(), None);
    let (client, waiter) = server.client();
    leave_unsaved(&client, &waiter);
    detach(client, &server);

    let id = server.session().to_string();
    let out = run_wolf(
        &state,
        &["get-session", "--session", &id, "-o", "json"],
        None,
    );
    let object = json_exit(
        &out,
        0,
        "wolf get-session of a session with an unsaved buffer",
    );
    assert_eq!(
        object.get("unsaved"),
        Some(&Value::Bool(true)),
        "get-session of a session whose buffer holds typed, unsaved text must report unsaved \
         true; it printed {object:?}. false means the clean answer was reported, null that Neovim \
         gave none"
    );
    server.end();
}

/// SX10. `get-session` of a saved session no server runs prints its row with `running` false, no
/// `protocol` and nothing running.
#[test]
fn get_session_reports_a_saved_session() {
    enter_server_base();
    let state = server_state_dir();
    let dir = server_cwd();
    let session = saved_session(&state, &dir);
    let id = session.to_string();
    let out = run_wolf(
        &state,
        &["get-session", "--session", &id, "-o", "json"],
        None,
    );
    assert_json(
        &out,
        0,
        &json!({
            "id": id,
            "dir": dir.to_string_lossy(),
            "running": false,
            "protocol": null,
            "unsaved": false,
            "programs": [],
            "tabs": [],
        }),
        "wolf get-session of a saved session no server runs",
    );
}

/// SX11. `get-session` of an ID no session has is `not-found`.
#[test]
fn get_session_of_no_session_is_not_found() {
    enter_server_base();
    let state = server_state_dir();
    std::fs::create_dir_all(&state).expect("failed to create the state dir");
    let id = SessionId::random().to_string();
    let out = run_wolf(
        &state,
        &["get-session", "--session", &id, "-o", "json"],
        None,
    );
    assert_json_failure(&out, "not-found", 1, "wolf get-session of a fresh ID");
}

/// SX12. `get-session` with no `--session` takes `WOLF_SESSION_ID`.
#[test]
fn get_session_defaults_to_wolf_session_id() {
    enter_server_base();
    let state = server_state_dir();
    let session = saved_session(&state, &server_cwd());
    let out = run_wolf(&state, &["get-session", "-o", "json"], Some(session));
    let object = json_exit(
        &out,
        0,
        &format!("wolf get-session with no --session and WOLF_SESSION_ID={session}"),
    );
    assert_eq!(
        object.get("id"),
        Some(&Value::from(session.to_string())),
        "get-session with no --session must report the session WOLF_SESSION_ID names, \
         {session}; it printed {object:?}"
    );
}

/// SX27. A session that shares a running session's socket name but is not it, and has no saved
/// row, is `not-found`.
#[test]
fn a_session_sharing_a_socket_name_is_not_found() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let server = start_server(&state, &server_cwd(), Some(SessionId::random()));
    let s1 = server.session();
    let text = s1.to_string();
    let last = if text.ends_with('0') { '1' } else { '0' };
    let s2 = SessionId::parse(&format!("{}{last}", &text[..text.len() - 1]))
        .expect("an ID with its last digit changed parses");
    assert_eq!(
        registry::socket_name(s2),
        registry::socket_name(s1),
        "premise: {s2} shares {s1}'s socket name"
    );

    let out = run_wolf(
        &state,
        &["get-session", "--session", &s2.to_string(), "-o", "json"],
        None,
    );
    assert_json_failure(
        &out,
        "not-found",
        1,
        &format!("wolf get-session of {s2}, whose socket name {s1}'s server answers on"),
    );
    server.end();
}

/// SX13a. `delete-session` refuses while a client shows the session in a tab, naming the tab, and
/// the session goes on.
#[test]
fn delete_session_refuses_an_attached_tab() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let server = start_server(&state, &server_cwd(), None);
    let tab = TabId::random();
    let (client, _waiter) = client_with_tab(&server, tab);

    let id = server.session().to_string();
    let what = "wolf delete-session of a session a client shows in a tab";
    let out = run_wolf(
        &state,
        &["delete-session", "--session", &id, "-o", "json"],
        None,
    );
    let error = refusal(&out, what);
    let got: Vec<Value> = ["tabs", "unsaved", "waiting", "programs"]
        .iter()
        .map(|key| error[*key].clone())
        .collect();
    assert_eq!(
        got,
        vec![
            json!([{ "id": tab.to_string(), "remote": false, "machine": host() }]),
            Value::Null,
            Value::Null,
            json!([]),
        ],
        "{what} must name the attached tab, and leave unsaved and waiting null since the server \
         was not asked, as [tabs, unsaved, waiting, programs]; its error is {error:?}"
    );
    assert!(
        server.identify().session == server.session() && !client.ended(),
        "the session must go on after a refused delete-session; the client reads ended {}",
        client.ended()
    );
    drop(client);
    server.end();
}

/// SX13b. `delete-session` refuses while Neovim holds an unsaved buffer and no client is attached,
/// and the session goes on.
#[test]
fn delete_session_refuses_an_unsaved_buffer() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let server = start_server(&state, &server_cwd(), None);
    let (client, waiter) = server.client();
    leave_unsaved(&client, &waiter);
    detach(client, &server);

    let id = server.session().to_string();
    let what = "wolf delete-session of a session with an unsaved buffer and no client";
    let out = run_wolf(
        &state,
        &["delete-session", "--session", &id, "-o", "json"],
        None,
    );
    let error = refusal(&out, what);
    assert_eq!(
        (error["unsaved"].clone(), error["tabs"].clone()),
        (Value::Bool(true), json!([])),
        "{what} must report unsaved true and no tab, as (unsaved, tabs); its error is {error:?}"
    );
    let reply = registry::connect(&state, server.session())
        .map_err(|e| format!("{e:?}"))
        .and_then(|stream| wolf_core::session::identify(stream).map_err(|e| format!("{e:?}")));
    assert!(
        reply.is_ok(),
        "the session must go on after a refused delete-session; identifying it gave {reply:?}"
    );
    server.end();
}

/// SX13c. `delete-session` refuses while a terminal runs a program and no client is attached,
/// naming the program.
#[test]
fn delete_session_refuses_a_running_program() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let server = start_server(&state, &server_cwd(), None);
    let (client, waiter) = server.client();
    let terminal = open_session(&client, TerminalTarget::Window(0), interactive_sh());
    run_line(&client, terminal, "sleep 300");
    wait_running(&client, &waiter, terminal, true);
    detach(client, &server);

    let id = server.session().to_string();
    let what = "wolf delete-session of a session whose terminal runs sleep, with no client";
    let out = run_wolf(
        &state,
        &["delete-session", "--session", &id, "-o", "json"],
        None,
    );
    let error = refusal(&out, what);
    assert_eq!(
        (error["programs"].clone(), error["tabs"].clone()),
        (json!(["sleep"]), json!([])),
        "{what} must name the running sleep and no tab, as (programs, tabs); its error is {error:?}"
    );
    server.end();
}

/// SX13d. `delete-session --force` ends a session with an attached tab and an unsaved buffer: the
/// client reads it ended, the server exits, and the session is neither listed nor saved.
#[test]
fn delete_session_force_ends_and_closes_attached_tabs() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let mut server = start_server(&state, &server_cwd(), None);
    let session = server.session();
    let (client, waiter) = client_with_tab(&server, TabId::random());
    leave_unsaved(&client, &waiter);

    let id = session.to_string();
    let what = "wolf delete-session --force of a session with a tab and an unsaved buffer";
    let out = run_wolf(
        &state,
        &["delete-session", "--session", &id, "--force", "-o", "json"],
        None,
    );
    assert_json(&out, 0, &json!({ "session": id }), what);
    poll_until(
        &waiter,
        "the attached client to read the session ended, as ended()",
        || client.ended(),
        |ended| *ended,
    );
    let status = server.wait_exit(FLUSH_TIMEOUT);
    assert!(
        status.is_some(),
        "the server of session {session} must exit within {FLUSH_TIMEOUT:?} of {what}; it still \
         runs"
    );
    let listed = wolf_core::session::list_sessions(&state);
    let row = SessionStore::open(&state).read(session).is_some();
    assert!(
        !listed.iter().any(|l| l.id == session) && !row,
        "the deleted session {session} must be neither listed nor saved; the listing is \
         {listed:?} and a saved row exists: {row}"
    );
}

/// SX13e. `delete-session` of a saved session removes its row.
#[test]
fn delete_session_removes_a_saved_session() {
    enter_server_base();
    let state = server_state_dir();
    let session = saved_session(&state, &server_cwd());
    let id = session.to_string();
    let out = run_wolf(
        &state,
        &["delete-session", "--session", &id, "-o", "json"],
        None,
    );
    assert_json(
        &out,
        0,
        &json!({ "session": id }),
        "wolf delete-session of a saved session",
    );
    let out = run_wolf(
        &state,
        &["get-session", "--session", &id, "-o", "json"],
        None,
    );
    assert_json_failure(
        &out,
        "not-found",
        1,
        "wolf get-session of a saved session just deleted",
    );
}

/// SX13f. `delete-session` of an ID no session has is `not-found`.
#[test]
fn delete_session_of_no_session_is_not_found() {
    enter_server_base();
    let state = server_state_dir();
    std::fs::create_dir_all(&state).expect("failed to create the state dir");
    let id = SessionId::random().to_string();
    let out = run_wolf(
        &state,
        &["delete-session", "--session", &id, "-o", "json"],
        None,
    );
    assert_json_failure(&out, "not-found", 1, "wolf delete-session of a fresh ID");
}

/// A raw listener at the application's socket under `state`, which accepts nothing, so a `wolf`
/// that reaches it waits.
fn raw_app_listener(state: &Path) -> UnixListener {
    std::fs::create_dir_all(state).expect("failed to create the state dir");
    UnixListener::bind(state.join(wolf_core::OPEN_SOCKET_NAME))
        .expect("failed to bind the raw listener")
}

/// Whether anybody has connected to `listener`.
fn connected(listener: &UnixListener) -> bool {
    listener
        .set_nonblocking(true)
        .expect("set_nonblocking failed");
    match listener.accept() {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => false,
        Err(e) => panic!("accept on the raw listener failed: {e}"),
    }
}

/// Whether `client`'s open files hold `path`.
fn holds(client: &SessionClient, path: &Path) -> bool {
    client
        .open_files()
        .is_some_and(|files| files.files.iter().any(|f| f == path))
}

/// SX5a and SX5b. `wolf FILE` run in a session's terminal opens the file in that session's server,
/// exits 0, and never reaches the application's socket.
#[test]
fn wolf_file_in_a_sessions_terminal_opens_in_its_server() {
    let base = enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let dir = server_cwd();
    let file = dir.join("f.md");
    std::fs::write(&file, "# f\n").expect("failed to write f.md");
    let server = start_server(&state, &dir, None);
    let session = server.session();
    let raw = raw_app_listener(&state);
    let (client, waiter) = server.client();

    let script = format!(
        "printf 'sid=[%s]{SID_DONE}\\n' \"$WOLF_SESSION_ID\"; cd '{}' && '{}' '{}'; \
         printf '{WOLF_EXIT}%s|\\n' \"$?\"; exec sleep 1000",
        base.display(),
        wolf_copy().display(),
        file.display()
    );
    let terminal = open_session(&client, TerminalTarget::Window(0), sh_script(&script));
    let frame = wait_for_text(&client, &waiter, terminal, SID_DONE);
    let text = frame_text(&frame);
    assert!(
        text.contains(&format!("sid=[{session}]")),
        "premise: the session's terminal must carry WOLF_SESSION_ID={session}; the frame \
         reads:\n{text}"
    );

    let (exited, reached_app) = poll_until(
        &waiter,
        "the terminal's wolf to exit, or the application's socket to be reached, as (the \
         terminal's text, reached)",
        || {
            let text = client
                .terminal_frame(terminal)
                .map(|frame| frame_text(&frame))
                .unwrap_or_default();
            (text, connected(&raw))
        },
        |(text, reached)| text.contains(WOLF_EXIT) || *reached,
    );
    assert!(
        !reached_app,
        "wolf FILE run in a session's terminal must go to the session's server; it connected to \
         the application's socket"
    );
    assert!(
        exited.contains(&format!("{WOLF_EXIT}0|")),
        "wolf FILE run in a session's terminal must exit 0; the terminal reads:\n{exited}"
    );
    poll_until(
        &waiter,
        &format!(
            "the session to open {} once its terminal's wolf exited 0, as whether its open files \
             hold it",
            file.display()
        ),
        || holds(&client, &file),
        |held| *held,
    );
    drop(client);
    server.end();
}

/// Opens a second window on the startup buffer through `client`, and waits for it, so that `:q`
/// on a file's window leaves the tab a pane.
fn split_window(client: &SessionClient, waiter: &FlushWaiter) {
    ex_command(client, "vsplit");
    poll_until(
        waiter,
        "premise: :vsplit to leave the session two windows, as the count of windows",
        || client.read_snapshot().win_buffers.len(),
        |windows| *windows >= 2,
    );
}

/// Runs `wolf -o json --wait FILE` with `WOLF_SESSION_ID` naming `server`'s session, waits for
/// `client` to show `FILE`, asserts `wolf` still waits after [`WAIT_SETTLE`], then types `close`
/// in `FILE`'s window and returns `wolf`'s output.
fn wait_closed_by(
    state: &Path,
    server: &ServerChild,
    client: &SessionClient,
    waiter: &FlushWaiter,
    file: &Path,
    close: &str,
) -> Output {
    let path = file.to_string_lossy().into_owned();
    let args = ["-o", "json", "--wait", path.as_str()];
    let mut child = spawn_wolf(state, &args, Some(server.session()));
    let what = format!("wolf {args:?} with the session's WOLF_SESSION_ID");
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while !holds(client, file) {
        if let Some(status) = child.try_wait().expect("try_wait failed") {
            let out = child
                .wait_with_output()
                .expect("failed to collect the output");
            panic!(
                "{what} exited {status} before the session opened the file; stdout:\n{}\n\
                 stderr:\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what}: the session did not open the file within {FLUSH_TIMEOUT:?}");
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    settle_for(waiter, WAIT_SETTLE);
    if let Some(status) = child.try_wait().expect("try_wait failed") {
        panic!(
            "{what} must still wait {WAIT_SETTLE:?} after its file opened, until its buffer \
             closes; it exited {status}"
        );
    }
    ex_command(client, &format!("exe bufwinnr('{path}') . 'wincmd w'"));
    ex_command(client, close);
    wait_to_end(child, &what)
}

/// SX5c. `wolf --wait FILE` run with a session's `WOLF_SESSION_ID` waits in that session's server
/// until the buffer closes, then exits 0, its JSON naming the session.
#[test]
fn a_wait_through_the_server_ends_when_the_buffer_closes() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let dir = server_cwd();
    let file = dir.join("g.md");
    std::fs::write(&file, "# g\n").expect("failed to write g.md");
    let server = start_server(&state, &dir, None);
    let (client, waiter) = server.client();
    split_window(&client, &waiter);

    let out = wait_closed_by(&state, &server, &client, &waiter, &file, "q");
    assert_json(
        &out,
        0,
        &json!({ "session": server.session().to_string(), "window": null, "tab": null }),
        "wolf --wait FILE through the session's server, whose buffer :q closed,",
    );
    drop(client);
    server.end();
}

/// SX5d. `:cq` in the window of a file a session's server waits on ends the wait with status 1.
#[test]
fn cq_through_the_server_ends_the_wait_with_1() {
    enter_server_base();
    let state = server_state_dir();
    let _ends = EndsSessions::new(&state);
    let dir = server_cwd();
    let file = dir.join("g.md");
    std::fs::write(&file, "# g\n").expect("failed to write g.md");
    let server = start_server(&state, &dir, None);
    let (client, waiter) = server.client();
    split_window(&client, &waiter);

    let out = wait_closed_by(&state, &server, &client, &waiter, &file, "cq");
    assert_json_failure(
        &out,
        "wait-failed",
        1,
        "wolf --wait FILE through the session's server, whose buffer :cq closed,",
    );
    drop(client);
    server.end();
}

/// SX14a. `new-tab --session S` of a saved session no server runs sends `new-tab` naming it
/// without starting it, since the front-end starts it, and prints the session the front-end
/// attached.
#[test]
fn new_tab_with_a_saved_session_sends_it_unstarted() {
    enter_server_base();
    let state = server_state_dir();
    let mut ends = EndsSessions::new(&state);
    let session = saved_session(&state, &server_cwd());
    ends.sessions.push(session);
    let wake: WakeFn = Arc::new(|| {});
    let listener = OpenListener::bind(&state, wake)
        .unwrap_or_else(|e| panic!("OpenListener::bind failed: {e:?}"));
    listener.take_window_commands();

    let id = session.to_string();
    let args = ["new-tab", "--session", id.as_str(), "-o", "json"];
    let what = format!("wolf {args:?} of a saved session");
    let mut child = spawn_wolf(&state, &args, None);
    let deadline = Instant::now() + RUN_WAIT;
    let taken = loop {
        if let Some(Queued::Command(taken)) = listener.drain_queued().into_iter().next() {
            break taken;
        }
        if let Some(status) = child.try_wait().expect("try_wait failed") {
            let out = child
                .wait_with_output()
                .expect("failed to collect the output");
            panic!(
                "{what} exited {status} before its command was queued; stdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what} queued no command within {RUN_WAIT:?}");
        }
        std::thread::sleep(POLL_INTERVAL);
    };
    let running = registry::running(&state, session);
    let command = taken.command.clone();
    let (window, tab) = (WindowId::random(), TabId::random());
    taken.done(Some(session), Some(window), Some(tab));
    let out = wait_to_end(child, &what);
    assert!(
        matches!(&command, WindowCommand::NewTab { session: Some(s), .. } if *s == session),
        "{what} must send new-tab naming session {session}; it sent {command:?}"
    );
    assert!(
        !running,
        "{what} must send the command without starting session {session}, which the front-end \
         starts; a server ran it when the command was drained"
    );
    assert_json(
        &out,
        0,
        &json!({ "session": id, "window": window.to_string(), "tab": tab.to_string() }),
        &what,
    );
}

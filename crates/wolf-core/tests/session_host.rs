//! Real-Neovim tests of the `wolf` command with `--host` against `specs/wolf-command.md` §1, §2,
//! §3 and §5: `list-sessions`, `new-session`, `get-session` and `delete-session` answered for a
//! machine's real session servers and saved rows through its broker; `new-window`, `new-tab`,
//! `open-file` and the first form finding their session or path on the machine, a relative path
//! against its home, before they reach this machine's application naming the machine; the
//! commands that name only this machine's windows and tabs refusing `--host` before any channel;
//! a machine `ssh` cannot reach; and the `ssh` a run starts, with the control socket an
//! application of this machine uses and the machine's `remote-wolf` path.
//!
//! No `sshd` runs. Each `wolf` run's `WOLF_SSH_BIN` names a stand-in, written once per binary by
//! [`host_base`], that runs the remote command on this machine as `sshd` would, in a directory of
//! [`MACHINES`] that is the machine's home (`notes/crates-wolf-core-tests-decisions.md#a-stand-in-for-ssh`).
//! Each `wolf` is a copy of the built binary in the base ([`wolf_copy`]), so no front-end sits
//! beside it to launch, run with a local state dir and a `WOLF_CONFIG_DIR` of the case's own
//! ([`Case`]), so no run reads or writes the user's preferences. Each case uses machines of its
//! own and holds an [`EndsRemoteSessions`] for each, so no server it or a broker started outlives
//! the run. A case that reaches the application binds an `OpenListener` in its local state dir,
//! takes the window commands, and answers each `done` with IDs of its own.
//!
//! ## Premises about the components
//!
//! - `sshd` runs a command as the account's shell with `-c` and the command, in the account's
//!   home, with `HOME`, `SHELL` and a system `PATH` set; the stand-in does the same under `env -i`,
//!   with `/bin/sh` as the shell and no login profile. A real `sshd` is a person's check, PC4.
//! - The machines share this machine's filesystem, so a path resolved on this machine and one
//!   resolved on a machine differ only by the working directory each resolves a relative path
//!   against: the base for `wolf`, the machine's home for its broker. No case names a directory of
//!   a home that also exists under the base.
//! - A machine's state dir is `s` in its home, as the stand-in sets it, which is
//!   `machines/<name>/s` from the base, so a server a case starts there and a row it writes there
//!   are the machine's, as its broker finds them.
//! - The listener queues an open request before it answers `taken`, and a command once it has
//!   answered it, so a drain after a run that ended finds what the run sent.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use common::{
    enter_server_base, hermetic_state_dir, internal_server, link_wolf_copy, poll_until,
    require_nvim_bin, server_cwd, server_init_lua, wake_channel, wolf_bin, write_executable,
    FlushWaiter, ServerChild, FLUSH_TIMEOUT, POLL_INTERVAL, SERVER_START_WAIT,
};
use serde_json::{json, Map, Value};
use wolf_core::app_state::{Node, Pane, Tab, TabContent};
use wolf_core::config::CONFIG_FILE_NAME;
use wolf_core::session::protocol::PROTOCOL_VERSION;
use wolf_core::session::{end_session, list_sessions, registry, SessionListing, SessionStore};
use wolf_core::state::swap_dir_name;
use wolf_core::{
    ClientOptions, OpenListener, OpenRequest, PreviewTheme, Queued, SessionClient, SessionId,
    TabId, TakenCommand, WakeFn, WindowCommand, WindowId, WOLF_SESSION_ID_ENV,
};
use wolf_test_support::ssh_stand_in;

/// How long one `wolf` run may take before it is killed and the case fails: past a server's
/// start, which `new-session` waits for through the broker.
const RUN_WAIT: Duration = Duration::from_secs(60);

/// How long a case waits before it asserts that a run queued nothing more.
const ABSENCE_SETTLE: Duration = Duration::from_millis(200);

/// The machines' directory under the base, each machine's home a directory in it named for it.
const MACHINES: &str = "machines";

/// The stand-in for `ssh`, under the base.
const STAND_IN: &str = "ssh-host-stand-in";

/// A machine's state directory, relative to its home, where the stand-in starts the command.
const REMOTE_STATE: &str = "s";

/// The prefix of a call file, which the stand-in names `call-<pid>`.
const CALL_PREFIX: &str = "call-";

/// A directory of a machine's home, named by its path relative to the home.
const PROJECT: &str = "project";

/// A directory of a machine's home that the open cases name, relative to the home.
const NOTES: &str = "notes";

/// A name no machine's home and no base holds.
const MISSING: &str = "missing";

/// The text of the stand-in, with `root` the machines' directory: it records its arguments in
/// the machine's `call-<pid>` file, one a line, then runs the command as `sshd` would. A machine
/// with no directory under `root` is one `ssh` cannot resolve.
fn stand_in_script(root: &Path) -> String {
    let before = format!(
        r#"root={root}
printf '%s\n' "$@" > "$root/call-$$"
"#,
        root = quoted(root),
    );
    let after = format!(
        r#"dir="$root/$machine"
if [ ! -d "$dir" ]; then
  rm -f "$root/call-$$"
  printf 'ssh: Could not resolve hostname %s: Name or service not known\n' "$machine" >&2
  exit 255
fi
mv "$root/call-$$" "$dir/call-$$"
cd "$dir" || exit 255
exec /usr/bin/env -i HOME="$dir" SHELL=/bin/sh PATH=/usr/bin:/bin TMPDIR="${{TMPDIR:-/tmp}}" \
  WOLF_STATE_DIR={state} WOLF_NVIM_BIN={nvim} WOLF_INIT_LUA={init} /bin/sh -c "$*"
"#,
        state = REMOTE_STATE,
        nvim = quoted(&require_nvim_bin()),
        init = quoted(&server_init_lua()),
    );
    ssh_stand_in(&before, &after)
}

/// `path` in POSIX single quotes.
fn quoted(path: &Path) -> String {
    let text = path
        .to_str()
        .unwrap_or_else(|| panic!("{} is not UTF-8", path.display()));
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Enters the base, points the test's own `WOLF_STATE_DIR` at the binary's throwaway directory,
/// and writes the machines' directory and the stand-in, once per binary; returns the base. Every
/// case calls it before any other step, through [`machine`].
fn host_base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let base = enter_server_base().to_path_buf();
        hermetic_state_dir();
        let machines = base.join(MACHINES);
        std::fs::create_dir(&machines)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", machines.display()));
        write_executable(&base.join(STAND_IN), stand_in_script(&machines).as_bytes());
        base
    })
}

/// The copy of the built `wolf` at `bin/wolf` in the base, linked once per binary.
fn wolf_copy() -> PathBuf {
    static COPY: OnceLock<PathBuf> = OnceLock::new();
    COPY.get_or_init(|| {
        let copy = host_base().join("bin").join("wolf");
        link_wolf_copy(&copy);
        copy
    })
    .clone()
}

/// A machine the stand-in reaches by its name.
struct Machine {
    /// The name given to `ssh`.
    name: String,
    /// Its home, absolute and canonical.
    home: PathBuf,
    /// Its state directory, relative to the base the test runs in.
    state: PathBuf,
}

impl Machine {
    /// Its `wolf`, which its `remote-wolf` names.
    fn wolf(&self) -> PathBuf {
        self.home.join("bin").join("wolf")
    }
}

/// Makes the machine `name`: its home, with no login profile, and its `bin/wolf`, which execs the
/// built `wolf` with its arguments.
fn machine(name: &str) -> Machine {
    let home = host_base().join(MACHINES).join(name);
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", bin.display()));
    let wolf = format!("#!/bin/sh\nexec {} \"$@\"\n", quoted(&wolf_bin()));
    write_executable(&bin.join("wolf"), wolf.as_bytes());
    Machine {
        name: name.to_owned(),
        home,
        state: Path::new(MACHINES).join(name).join(REMOTE_STATE),
    }
}

/// Makes the directory `name` under `machine`'s home and returns its canonical path.
fn home_dir(machine: &Machine, name: &str) -> PathBuf {
    let dir = machine.home.join(name);
    std::fs::create_dir(&dir).unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
    std::fs::canonicalize(&dir)
        .unwrap_or_else(|e| panic!("failed to canonicalize {}: {e}", dir.display()))
}

/// `path` as text, as a listing and the command's JSON carry it.
fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// What one case's `wolf` runs share: a local state dir, relative to the base, and a
/// `WOLF_CONFIG_DIR` whose `wolf-config.yaml` maps each of its machines to that machine's `wolf`.
struct Case {
    local: PathBuf,
    config: PathBuf,
}

/// The case `name` over `machines`. Its config holds the font fields with values no
/// default has, so a file that failed to parse cannot pass for one that names `remote-wolf`.
fn case(name: &str, machines: &[&Machine]) -> Case {
    let config = host_base().join(format!("{name}-config"));
    std::fs::create_dir(&config)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", config.display()));
    let mut yaml =
        "config:\n  font-family: \"Fira Code\"\n  font-size: 16\n  line-height: 150\n".to_owned();
    if !machines.is_empty() {
        yaml.push_str("  remote-wolf:\n");
    }
    for machine in machines {
        yaml.push_str(&format!(
            "    \"{}\": \"{}\"\n",
            machine.name,
            text(&machine.wolf())
        ));
    }
    let file = config.join(CONFIG_FILE_NAME);
    std::fs::write(&file, yaml)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", file.display()));
    Case {
        local: PathBuf::from(format!("{name}-local")),
        config,
    }
}

/// `wolf args` in the base, with the case's state dir and config dir, the stand-in as `ssh`, the
/// harness's Neovim and `init.lua`, no `XDG_ACTIVATION_TOKEN`, and `WOLF_SESSION_ID` set to
/// `session` when given and removed otherwise.
fn wolf_command(case: &Case, args: &[&str], session: Option<SessionId>) -> Command {
    let mut cmd = Command::new(wolf_copy());
    cmd.args(args)
        .current_dir(host_base())
        .env("WOLF_STATE_DIR", &case.local)
        .env("WOLF_CONFIG_DIR", &case.config)
        .env("WOLF_SSH_BIN", host_base().join(STAND_IN))
        .env("WOLF_NVIM_BIN", require_nvim_bin())
        .env("WOLF_INIT_LUA", server_init_lua())
        .env_remove(WOLF_SESSION_ID_ENV)
        .env_remove("XDG_ACTIVATION_TOKEN");
    if let Some(session) = session {
        cmd.env(WOLF_SESSION_ID_ENV, session.to_string());
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

/// Starts `wolf args` as [`wolf_command`] makes it.
fn spawn_wolf(case: &Case, args: &[&str], session: Option<SessionId>) -> Child {
    wolf_command(case, args, session)
        .spawn()
        .unwrap_or_else(|e| panic!("failed to spawn wolf {args:?}: {e}"))
}

/// Runs `wolf args` as [`wolf_command`] makes it to its end.
fn run_wolf(case: &Case, args: &[&str], session: Option<SessionId>) -> Output {
    wait_to_end(spawn_wolf(case, args, session), &format!("wolf {args:?}"))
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
        "{what} must exit {code}; it exited {:?} (None is a signal, 101 a panic, 1 a refusal or \
         an ID naming nothing, 2 a usage error or an unreachable machine or Wolf). \
         stdout:\n{stdout}\nstderr:\n{stderr}",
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
         the command's JSON contract, and another value that the command answered for another \
         session, directory or machine."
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

/// Force-ends, on drop, every session a listing finds under its machine's state. When its case
/// panics, it first waits up to [`SERVER_START_WAIT`] for each of `sessions` to accept a connect,
/// and force-ends each that does, since a server still starting is in no listing.
struct EndsRemoteSessions {
    state: PathBuf,
    sessions: Vec<SessionId>,
}

impl EndsRemoteSessions {
    /// A guard over the sessions of `machine`, which knows no ID yet.
    fn new(machine: &Machine) -> EndsRemoteSessions {
        EndsRemoteSessions {
            state: machine.state.clone(),
            sessions: Vec::new(),
        }
    }
}

impl Drop for EndsRemoteSessions {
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

/// One run of the stand-in for `machine`: its arguments, by its call file.
fn calls(machine: &Machine) -> Vec<Vec<String>> {
    let entries = std::fs::read_dir(&machine.home)
        .unwrap_or_else(|e| panic!("failed to list {}: {e}", machine.home.display()));
    let mut calls = Vec::new();
    for entry in entries {
        let entry = entry.unwrap_or_else(|e| panic!("failed to read an entry: {e}"));
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(CALL_PREFIX) {
            continue;
        }
        let text = std::fs::read_to_string(entry.path())
            .unwrap_or_else(|e| panic!("failed to read call file {name}: {e}"));
        calls.push(text.lines().map(str::to_owned).collect());
    }
    calls
}

/// A foreground server of a fresh session in `dir` under `machine`'s state, as its broker finds
/// it.
fn start_remote_server(machine: &Machine, dir: &Path) -> ServerChild {
    ServerChild::start(
        internal_server(&wolf_bin(), &machine.state, dir, None),
        &machine.state,
    )
}

/// Writes a saved row for a fresh session in `dir` under `machine`'s state, a lone edit pane on a
/// file of `dir`, as a server that was killed leaves it, and returns the session.
fn saved_session(machine: &Machine, dir: &Path) -> SessionId {
    let file = dir.join("saved.md");
    std::fs::write(&file, "# saved\n").expect("failed to write saved.md");
    let directory = text(dir);
    let tab = Tab {
        id: TabId::random(),
        directory: directory.clone(),
        content: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: text(&file),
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
        SessionStore::open(&machine.state).write(session, &directory, &tab),
        "premise: session {session}'s saved row must be written under {}",
        machine.state.display()
    );
    session
}

/// A client of `server` showing the session in `tab`, once its replica holds the first flush and
/// the server lists it.
fn client_with_tab(server: &ServerChild, tab: TabId) -> (SessionClient, FlushWaiter) {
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

/// The application's listener in `case`'s state dir, taking window commands.
fn listen(case: &Case) -> OpenListener {
    let wake: WakeFn = Arc::new(|| {});
    let listener = OpenListener::bind(&case.local, wake)
        .unwrap_or_else(|e| panic!("OpenListener::bind failed: {e:?}"));
    listener.take_window_commands();
    listener
}

/// The command `child`, a `wolf` run described by `what`, sent `listener`, once queued, with the
/// child; panics when the run ends first or queues nothing within [`RUN_WAIT`].
fn drain_command(listener: &OpenListener, mut child: Child, what: &str) -> (TakenCommand, Child) {
    let deadline = Instant::now() + RUN_WAIT;
    loop {
        let queued = listener.drain_queued();
        if !queued.is_empty() {
            assert_eq!(
                queued.len(),
                1,
                "{what} must queue one command; the drain holds {queued:?}"
            );
            match queued.into_iter().next() {
                Some(Queued::Command(taken)) => return (taken, child),
                other => panic!("{what} must queue a command; it queued {other:?}"),
            }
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
    }
}

/// Asserts `listener` queued nothing, after [`ABSENCE_SETTLE`], since `what`.
fn assert_nothing_queued(listener: &OpenListener, what: &str) {
    std::thread::sleep(ABSENCE_SETTLE);
    let queued = listener.drain_queued();
    assert!(
        queued.is_empty(),
        "{what} must reach no application; the listener queued {queued:?}"
    );
}

/// HS1. `list-sessions --host M` lists M's running and saved sessions, each row exactly `id`,
/// `dir` and `running`, and none of this machine's.
#[test]
fn list_sessions_with_host_lists_the_machines_sessions() {
    let m = machine("hs1-list");
    let _ends = EndsRemoteSessions::new(&m);
    let case = case("hs1", &[&m]);
    let (running_dir, saved_dir) = (home_dir(&m, "running"), home_dir(&m, "saved"));
    let server = start_remote_server(&m, &running_dir);
    let running = server.session();
    let saved = saved_session(&m, &saved_dir);
    let local = ServerChild::start(
        internal_server(&wolf_bin(), &case.local, &server_cwd(), None),
        &case.local,
    );

    let args = ["list-sessions", "--host", &m.name, "-o", "json"];
    let out = run_wolf(&case, &args, None);
    let object = json_exit(&out, 0, &format!("wolf {args:?}"));
    let rows = object
        .get("sessions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("list-sessions must print a `sessions` array; it printed {object:?}")
        });
    let row_of = |id: SessionId| rows.iter().find(|row| row["id"] == id.to_string());
    let want_running =
        json!({ "id": running.to_string(), "dir": text(&running_dir), "running": true });
    let want_saved = json!({ "id": saved.to_string(), "dir": text(&saved_dir), "running": false });
    assert_eq!(
        (row_of(running), row_of(saved), row_of(local.session())),
        (Some(&want_running), Some(&want_saved), None),
        "wolf {args:?} must list {}'s running session and its saved one, each exactly id, dir \
         and running, and not this machine's session {}, as (running row, saved row, local row); \
         None is a session missing. It printed {rows:?}",
        m.name,
        local.session()
    );
    local.end();
    server.end();
}

/// HS2. `new-session --host M --dir project` starts a server of a new session in the `project`
/// directory of M's home, canonical, and prints its ID; a `--dir` that names no directory there
/// is a usage error that starts nothing.
#[test]
fn new_session_with_host_starts_one_in_a_dir_of_the_remote_home() {
    let m = machine("hs2-new");
    let mut ends = EndsRemoteSessions::new(&m);
    let case = case("hs2", &[&m]);
    let project = home_dir(&m, PROJECT);

    let args = [
        "new-session",
        "--host",
        &m.name,
        "--dir",
        PROJECT,
        "-o",
        "json",
    ];
    let out = run_wolf(&case, &args, None);
    let object = json_exit(&out, 0, &format!("wolf {args:?}"));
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
    let want = SessionListing {
        id: session,
        dir: text(&project),
        running: true,
    };
    let listed = list_sessions(&m.state);
    assert!(
        listed.contains(&want),
        "after wolf {args:?}, {} must list {want:?}; it lists {listed:?}. The session with \
         another dir means the dir was not resolved against {}'s home, and no such session that \
         the printed ID is not the server's",
        m.name,
        m.name
    );
    let local = list_sessions(&case.local);
    assert!(
        local.is_empty(),
        "wolf {args:?} must start no session on this machine; its state lists {local:?}"
    );

    let args = [
        "new-session",
        "--host",
        &m.name,
        "--dir",
        MISSING,
        "-o",
        "json",
    ];
    let out = run_wolf(&case, &args, None);
    assert_json_failure(
        &out,
        "usage",
        2,
        &format!("wolf {args:?}, whose dir names no directory on {}", m.name),
    );
    let ids: Vec<SessionId> = list_sessions(&m.state).iter().map(|l| l.id).collect();
    assert_eq!(
        ids,
        vec![session],
        "a refused new-session must start nothing on {}; it lists the sessions {ids:?}, where \
         only {session} was started",
        m.name
    );
}

/// HS3. `get-session --host M` describes a running session of M with a client attached in a tab,
/// with the protocol version its server speaks, a saved one with none, and is `not-found` for an
/// ID no session of M has.
#[test]
fn get_session_with_host_describes_a_machines_session() {
    let m = machine("hs3-get");
    let _ends = EndsRemoteSessions::new(&m);
    let case = case("hs3", &[&m]);
    let (running_dir, saved_dir) = (home_dir(&m, "running"), home_dir(&m, "saved"));
    let server = start_remote_server(&m, &running_dir);
    let running = server.session();
    let tab = TabId::random();
    let (client, _waiter) = client_with_tab(&server, tab);
    let saved = saved_session(&m, &saved_dir);

    let id = running.to_string();
    let args = [
        "get-session",
        "--host",
        &m.name,
        "--session",
        &id,
        "-o",
        "json",
    ];
    assert_json(
        &run_wolf(&case, &args, None),
        0,
        &json!({
            "id": id,
            "dir": text(&running_dir),
            "running": true,
            "protocol": PROTOCOL_VERSION,
            "unsaved": false,
            "programs": [],
            "tabs": [{ "id": tab.to_string(), "remote": false, "machine": host() }],
        }),
        &format!(
            "wolf {args:?}, of a running session of {} with a clean buffer and a client of this \
             machine in a tab,",
            m.name
        ),
    );

    let id = saved.to_string();
    let args = [
        "get-session",
        "--host",
        &m.name,
        "--session",
        &id,
        "-o",
        "json",
    ];
    assert_json(
        &run_wolf(&case, &args, None),
        0,
        &json!({
            "id": id,
            "dir": text(&saved_dir),
            "running": false,
            "protocol": null,
            "unsaved": false,
            "programs": [],
            "tabs": [],
        }),
        &format!(
            "wolf {args:?}, of a saved session of {} no server runs,",
            m.name
        ),
    );

    let id = SessionId::random().to_string();
    let args = [
        "get-session",
        "--host",
        &m.name,
        "--session",
        &id,
        "-o",
        "json",
    ];
    assert_json_failure(
        &run_wolf(&case, &args, None),
        "not-found",
        1,
        &format!("wolf {args:?}, an ID no session of {} has,", m.name),
    );
    drop(client);
    server.end();
}

/// HS4. `delete-session --host M` refuses while a client shows the session in a tab, naming the
/// tab, and the session goes on; `--force` ends it.
#[test]
fn delete_session_with_host_refuses_an_attached_tab_and_force_ends_it() {
    let m = machine("hs4-delete");
    let _ends = EndsRemoteSessions::new(&m);
    let case = case("hs4", &[&m]);
    let server = start_remote_server(&m, &home_dir(&m, PROJECT));
    let session = server.session();
    let tab = TabId::random();
    let (client, _waiter) = client_with_tab(&server, tab);

    let id = session.to_string();
    let args = [
        "delete-session",
        "--host",
        &m.name,
        "--session",
        &id,
        "-o",
        "json",
    ];
    let what = format!(
        "wolf {args:?}, of a session of {} a client shows in a tab,",
        m.name
    );
    let error = refusal(&run_wolf(&case, &args, None), &what);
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
        registry::running(&m.state, session) && !client.ended(),
        "the session must go on after a refused delete-session: a server answers on its socket: \
         {}, and the client reads it ended: {}",
        registry::running(&m.state, session),
        client.ended()
    );

    let args = [
        "delete-session",
        "--host",
        &m.name,
        "--session",
        &id,
        "--force",
        "-o",
        "json",
    ];
    assert_json(
        &run_wolf(&case, &args, None),
        0,
        &json!({ "session": id }),
        &format!("wolf {args:?}"),
    );
    let deadline = Instant::now() + SERVER_START_WAIT;
    while registry::running(&m.state, session) {
        assert!(
            Instant::now() < deadline,
            "a server still answers on session {session}'s socket {SERVER_START_WAIT:?} after \
             wolf {args:?} exited 0"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
    drop(client);
}

/// HS5. `delete-session --host M` of a saved session removes its row, and of an ID no session of
/// M has is `not-found`.
#[test]
fn delete_session_with_host_removes_a_saved_session() {
    let m = machine("hs5-saved");
    let _ends = EndsRemoteSessions::new(&m);
    let case = case("hs5", &[&m]);
    let saved = saved_session(&m, &home_dir(&m, PROJECT));

    let id = saved.to_string();
    let args = [
        "delete-session",
        "--host",
        &m.name,
        "--session",
        &id,
        "-o",
        "json",
    ];
    assert_json(
        &run_wolf(&case, &args, None),
        0,
        &json!({ "session": id }),
        &format!("wolf {args:?}, of a saved session of {},", m.name),
    );
    assert!(
        SessionStore::open(&m.state).read(saved).is_none(),
        "wolf {args:?} exited 0, so {}'s store must no longer hold session {saved}'s row; it \
         does",
        m.name
    );

    let id = SessionId::random().to_string();
    let args = [
        "delete-session",
        "--host",
        &m.name,
        "--session",
        &id,
        "-o",
        "json",
    ];
    assert_json_failure(
        &run_wolf(&case, &args, None),
        "not-found",
        1,
        &format!("wolf {args:?}, an ID no session of {} has,", m.name),
    );
}

/// HS6. `new-tab --host M --dir project` sends `new-tab` naming M and the `project` directory of
/// M's home, canonical, and prints what the front-end answers; a `--dir` that names no directory
/// there is a usage error that reaches no application.
#[test]
fn new_tab_with_host_sends_the_machine_and_its_canonical_dir() {
    let m = machine("hs6-tab");
    let _ends = EndsRemoteSessions::new(&m);
    let case = case("hs6", &[&m]);
    let project = home_dir(&m, PROJECT);
    let listener = listen(&case);

    let args = ["new-tab", "--host", &m.name, "--dir", PROJECT, "-o", "json"];
    let what = format!("wolf {args:?}");
    let child = spawn_wolf(&case, &args, None);
    let (taken, child) = drain_command(&listener, child, &what);
    let command = taken.command.clone();
    let (window, tab) = (WindowId::random(), TabId::random());
    taken.done(None, Some(window), Some(tab));
    let out = wait_to_end(child, &what);
    assert_eq!(
        command,
        WindowCommand::NewTab {
            window: None,
            session: None,
            dir: Some(project.clone()),
            machine: Some(m.name.clone()),
        },
        "{what} must send new-tab naming {} and {}'s project, canonical; machine None means the \
         front-end would open it on this machine, and another dir that it was not resolved \
         against {}'s home",
        m.name,
        m.name,
        m.name
    );
    assert_json(
        &out,
        0,
        &json!({ "session": null, "window": window.to_string(), "tab": tab.to_string() }),
        &what,
    );

    let args = ["new-tab", "--host", &m.name, "--dir", MISSING, "-o", "json"];
    let what = format!("wolf {args:?}, whose dir names no directory on {}", m.name);
    assert_json_failure(&run_wolf(&case, &args, None), "usage", 2, &what);
    assert_nothing_queued(&listener, &what);
}

/// HS7. `new-window --host M --session S` sends `new-window` naming M and S, whether S runs or is
/// saved, and starts no saved one itself; an ID no session of M has is `not-found` and reaches no
/// application.
#[test]
fn new_window_with_host_sends_a_machines_session() {
    let m = machine("hs7-window");
    let mut ends = EndsRemoteSessions::new(&m);
    let case = case("hs7", &[&m]);
    let server = start_remote_server(&m, &home_dir(&m, "running"));
    let running = server.session();
    let saved = saved_session(&m, &home_dir(&m, "saved"));
    ends.sessions.push(saved);
    let listener = listen(&case);

    for (session, kind) in [(running, "running"), (saved, "saved")] {
        let id = session.to_string();
        let args = [
            "new-window",
            "--host",
            &m.name,
            "--session",
            &id,
            "-o",
            "json",
        ];
        let what = format!("wolf {args:?}, of a {kind} session of {},", m.name);
        let child = spawn_wolf(&case, &args, None);
        let (taken, child) = drain_command(&listener, child, &what);
        let started = registry::running(&m.state, session);
        let command = taken.command.clone();
        let (window, tab) = (WindowId::random(), TabId::random());
        taken.done(Some(session), Some(window), Some(tab));
        let out = wait_to_end(child, &what);
        assert_eq!(
            command,
            WindowCommand::NewWindow {
                session: Some(session),
                dir: None,
                machine: Some(m.name.clone()),
            },
            "{what} must send new-window naming session {session} on {}; machine None means the \
             front-end would look for the session on this machine",
            m.name
        );
        assert_eq!(
            started,
            session == running,
            "{what}: a server answers on session {session}'s socket on {} when the command is \
             drained: {started}; it must for the running session and must not for the saved \
             one, whose start is the front-end's",
            m.name
        );
        assert_json(
            &out,
            0,
            &json!({ "session": id, "window": window.to_string(), "tab": tab.to_string() }),
            &what,
        );
    }

    let id = SessionId::random().to_string();
    let args = [
        "new-window",
        "--host",
        &m.name,
        "--session",
        &id,
        "-o",
        "json",
    ];
    let what = format!("wolf {args:?}, an ID no session of {} has,", m.name);
    assert_json_failure(&run_wolf(&case, &args, None), "not-found", 1, &what);
    assert_nothing_queued(&listener, &what);
    server.end();
}

/// HS8. `wolf --host M FILE` and `open-file --host M --file DIR` send an open request naming M,
/// the path canonical on M, a relative one against its home, and no `WOLF_SESSION_ID`, with the
/// kind M's broker found; a file whose directory M lacks, and `--wait` on a directory of M, are
/// usage errors that reach no application.
#[test]
fn opens_with_host_resolve_on_the_machine() {
    let m = machine("hs8-open");
    let _ends = EndsRemoteSessions::new(&m);
    let case = case("hs8", &[&m]);
    let notes = home_dir(&m, NOTES);
    let listener = listen(&case);
    let inherited = Some(SessionId::random());

    let file = format!("{NOTES}/a.md");
    let rows = [
        (
            vec!["-o", "json", "--host", m.name.as_str(), file.as_str()],
            notes.join("a.md"),
            false,
        ),
        (
            vec![
                "open-file",
                "--host",
                m.name.as_str(),
                "--file",
                NOTES,
                "-o",
                "json",
            ],
            notes.clone(),
            true,
        ),
    ];
    for (args, path, directory) in rows {
        let what = format!("wolf {args:?} with a WOLF_SESSION_ID");
        let out = run_wolf(&case, &args, inherited);
        assert_json(
            &out,
            0,
            &json!({ "session": null, "window": null, "tab": null }),
            &what,
        );
        let expected = OpenRequest {
            path: Some(path),
            wait: false,
            session_id: None,
            machine: Some(m.name.clone()),
            directory,
        };
        assert_eq!(
            listener.drain_requests(),
            vec![expected.clone()],
            "{what} must send exactly {expected:?}: the path canonical on {}, resolved against \
             its home, with no session ID, since WOLF_SESSION_ID names a session of this \
             machine, and the kind its broker found",
            m.name
        );
    }

    let missing = format!("{MISSING}/a.md");
    let refused = [
        (
            vec!["-o", "json", "--host", m.name.as_str(), missing.as_str()],
            "whose directory names no directory there",
        ),
        (
            vec!["--wait", "-o", "json", "--host", m.name.as_str(), NOTES],
            "which waits on a directory there",
        ),
    ];
    for (args, why) in refused {
        let what = format!("wolf {args:?}, {why},");
        assert_json_failure(&run_wolf(&case, &args, None), "usage", 2, &what);
        assert_nothing_queued(&listener, &what);
    }
}

/// HS9. Every command that names only this machine's windows and tabs refuses `--host` as a
/// usage error, as do `new-window`, `new-tab` and the first form naming nothing on the machine,
/// and `get-session` with no `--session`, whose `WOLF_SESSION_ID` names a session of this
/// machine; none of them runs `ssh`.
#[test]
fn local_only_commands_refuse_host_before_any_channel() {
    let m = machine("hs9-local");
    let case = case("hs9", &[&m]);
    let (w, t) = (WindowId::random().to_string(), TabId::random().to_string());
    let rows: [(&[&str], Option<SessionId>); 12] = [
        (&["list-windows"], None),
        (&["get-window", "--window", &w], None),
        (&["close-window", "--window", &w], None),
        (&["focus-window", "--window", &w], None),
        (&["list-tabs"], None),
        (&["get-tab", "--tab", &t], None),
        (&["close-tab", "--tab", &t], None),
        (&["focus-tab", "--tab", &t], None),
        (&["new-window"], None),
        (&["new-tab", "--window", &w], None),
        (&[], None),
        (&["get-session"], Some(SessionId::random())),
    ];
    for (command, session) in rows {
        let mut args = command.to_vec();
        args.extend(["--host", m.name.as_str(), "-o", "json"]);
        let what = format!("wolf {args:?}, with WOLF_SESSION_ID {session:?},");
        assert_json_failure(&run_wolf(&case, &args, session), "usage", 2, &what);
        let calls = calls(&m);
        assert!(
            calls.is_empty(),
            "{what} must run no ssh to {}; the stand-in was run with {calls:?}",
            m.name
        );
    }
}

/// HS10. A machine `ssh` cannot reach is `unreachable`.
#[test]
fn a_machine_ssh_cannot_reach_is_unreachable() {
    host_base();
    let name = "hs10-nowhere";
    let home = host_base().join(MACHINES).join(name);
    assert!(
        !home.exists(),
        "premise: {} must not exist, so the stand-in cannot resolve {name}",
        home.display()
    );
    let case = case("hs10", &[]);
    let args = ["list-sessions", "--host", name, "-o", "json"];
    assert_json_failure(
        &run_wolf(&case, &args, None),
        "unreachable",
        2,
        &format!("wolf {args:?}, a machine ssh cannot resolve,"),
    );
}

/// Whether `args` holds `flag` directly followed by `value`.
fn follows(args: &[String], flag: &str, value: &str) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == flag && pair[1] == value)
}

/// HS11. The `ssh` a session command with `--host M` runs takes the control socket an
/// application of this machine uses for M, under the local state dir, with the control master,
/// and runs the `wolf` the config's `remote-wolf` names for M with no login shell.
#[test]
fn the_command_runs_ssh_with_the_applications_control_socket() {
    let m = machine("hs11-ssh");
    let _ends = EndsRemoteSessions::new(&m);
    let case = case("hs11", &[&m]);
    let args = ["list-sessions", "--host", &m.name, "-o", "json"];
    json_exit(&run_wolf(&case, &args, None), 0, &format!("wolf {args:?}"));

    let control = text(
        &case
            .local
            .join("ssh")
            .join(swap_dir_name(Path::new(&m.name))),
    );
    let command = format!("exec {} internal-broker", quoted(&m.wolf()));
    let calls = calls(&m);
    assert_eq!(
        calls.len(),
        1,
        "wolf {args:?} must run ssh to {} once; it ran it with {calls:?}",
        m.name
    );
    let call = &calls[0];
    assert_eq!(
        (
            follows(call, "-S", &control),
            follows(call, "-o", "ControlMaster=auto"),
            call.last().map(String::as_str),
        ),
        (true, true, Some(command.as_str())),
        "wolf {args:?} must run ssh with -S {control}, the control socket of an application \
         under its state dir, -o ControlMaster=auto, and the remote command {command:?}, as \
         (-S, ControlMaster, the command); it passed {call:?}"
    );
}

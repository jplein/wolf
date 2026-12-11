//! Tests of the real `wolf` binary against `specs/wolf-command.md`, its grammar, help, reserved
//! words, outputs, exit statuses and error codes, and against the invocation table and the channel
//! of `specs/cli-and-file-open.md` §1 and §2. The app is either a real `OpenListener` or a raw
//! `UnixListener` that records what it is sent and answers with scripted `OpenReply` lines, for
//! replies a real listener never sends, such as a status other than 0 or 1.
//!
//! The window and tab queries run against a real listener answering from an `AppStateStore` of
//! submitted windows ([`Case::listen_windows`]). The window commands run against a real listener
//! that takes them, the test standing in for the front-end: it drains the command `wolf` sends
//! and answers it ([`carry_out`]).
//!
//! The binary is Cargo's `CARGO_BIN_EXE_wolf`, or under Bazel the `:wolf` runfile named by
//! `WOLF_TEST_WOLF_BIN`. Each test works in its own case directory under one kept, canonical
//! base the binary changes into once ([`env`]): socket paths are named relative to it, because
//! no absolute one under Bazel's `TMPDIR` fits 103 bytes. Each `wolf` runs in its case's `work`
//! directory with `WOLF_STATE_DIR=../s`, relative too, and with no `WOLF_SESSION_ID` or
//! `XDG_ACTIVATION_TOKEN` unless a test sets one.
//!
//! Every test runs a copy of the binary at `bin/wolf` in the base, never the build's own: on
//! Linux the command starts the `wolf-gnome` beside it when nothing listens, and Cargo builds
//! the real app beside `CARGO_BIN_EXE_wolf`. The launcher's test puts a fake one beside a copy
//! of its own.
//!
//! A usage error must exit 2 before connecting. Exit 2 alone cannot show that, since a `wolf` that
//! connects and gets no answer also exits 2, so the raw listener checks that nobody connected
//! ([`run_unconnected`]).
//!
//! The spec's verbs, nouns, commands and flag letters are copied here ([`VERBS`], [`NOUNS`],
//! [`COMMANDS`]) rather than read from the binary, so a grammar that drifts from the spec fails.
//!
//! ## Premises about the components
//!
//! - `serde_json::from_str` refuses a second value after the first, so a stdout that parses as
//!   one `Value` holds one object and nothing more;
//!   [`json_output_is_one_object_indented_by_two_spaces_with_every_key`] asserts it.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use wolf_core::app_state::{Frame, Tab, TabContent, TabEntry, WindowEntry};
use wolf_core::{
    AppStateStore, ErrorCode, OpenListener, OpenReply, OpenRequest, OpenTarget, Queued, SessionId,
    TabId, TakenRequest, WakeFn, WindowCommand, WindowId,
};
use wolf_test_support::{resolve_test_runfile, write_executable};

/// The variable Bazel names the `wolf` runfile in.
const WOLF_BIN_ENV: &str = "WOLF_TEST_WOLF_BIN";

/// How long a `wolf` run may take before it is killed and the test fails.
const RUN_WAIT: Duration = Duration::from_secs(30);

/// How long the raw listener waits for a connection or a request line.
const SERVE_WAIT: Duration = Duration::from_secs(30);

/// The state dir every `wolf` is given, relative to its case's `work` directory.
const STATE_FROM_WORK: &str = "../s";

/// The variable `get-session` and `delete-session` take an absent `--session` from.
const SESSION_ENV: &str = "WOLF_SESSION_ID";

/// The variable a launcher hands `wolf` its activation token in.
const ACTIVATION_TOKEN_ENV: &str = "XDG_ACTIVATION_TOKEN";

/// The bytes a 103-byte socket path leaves for its state dir.
const DIR_AT_LIMIT: usize = 103 - 1 - wolf_core::OPEN_SOCKET_NAME.len();

struct Env {
    /// The copy at `bin/wolf` in the base, with no `wolf-gnome` beside it.
    bin: PathBuf,
    base: PathBuf,
}

/// The binary, copied into the base dir, and the base dir, entered once per test binary.
fn env() -> &'static Env {
    static ENV: OnceLock<Env> = OnceLock::new();
    ENV.get_or_init(|| {
        let bin = option_env!("CARGO_BIN_EXE_wolf")
            .map(PathBuf::from)
            .or_else(|| resolve_test_runfile(WOLF_BIN_ENV))
            .unwrap_or_else(|| {
                panic!(
                    "no wolf binary: Cargo sets CARGO_BIN_EXE_wolf for src/bin/wolf/main.rs, \
                     and Bazel names the :wolf runfile in {WOLF_BIN_ENV}. Neither means the \
                     binary or the target's data and env wiring is missing."
                )
            });
        let built = std::fs::canonicalize(&bin)
            .unwrap_or_else(|e| panic!("the wolf binary {} does not resolve: {e}", bin.display()));
        let kept = tempfile::Builder::new()
            .prefix("wolf-cmd")
            .tempdir()
            .expect("failed to create the base temp dir")
            .keep();
        let base = std::fs::canonicalize(&kept).expect("failed to canonicalize the base dir");
        std::env::set_current_dir(&base).expect("failed to enter the base dir");
        let bin = copy_wolf(&built, &base.join("bin"));
        Env { bin, base }
    })
}

/// Copies `built` to `dir/wolf`, creating `dir`, and returns the copy.
fn copy_wolf(built: &Path, dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).expect("failed to create the binary's dir");
    let copy = dir.join("wolf");
    let file = std::fs::File::open(built)
        .unwrap_or_else(|e| panic!("failed to open the wolf binary {}: {e}", built.display()));
    write_executable(&copy, file);
    copy
}

/// One test's directories: `c<n>/work`, where `wolf` runs, and `c<n>/s`, its state dir.
struct Case {
    /// `c<n>/s`, relative to the base, as this process names it.
    state: PathBuf,
    /// The absolute, canonical `work` directory.
    work: PathBuf,
}

fn new_case() -> Case {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let base = &env().base;
    let rel = PathBuf::from(format!("c{}", COUNTER.fetch_add(1, Ordering::Relaxed)));
    let work = base.join(&rel).join("work");
    std::fs::create_dir_all(&work).expect("failed to create the case's work dir");
    Case {
        state: rel.join("s"),
        work,
    }
}

impl Case {
    /// A real listener on the case's state dir.
    fn listen(&self) -> OpenListener {
        let wake: WakeFn = Arc::new(|| {});
        OpenListener::bind(&self.state, wake)
            .unwrap_or_else(|e| panic!("OpenListener::bind failed: {e:?}"))
    }

    /// A raw listener on the case's socket path.
    fn raw(&self) -> UnixListener {
        std::fs::create_dir_all(&self.state).expect("failed to create the state dir");
        UnixListener::bind(self.state.join(wolf_core::OPEN_SOCKET_NAME))
            .expect("failed to bind the raw listener")
    }

    /// `wolf args` in `work` with the case's state dir, and no `WOLF_SESSION_ID` or
    /// `XDG_ACTIVATION_TOKEN`.
    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(&env().bin);
        cmd.args(args)
            .current_dir(&self.work)
            .env("WOLF_STATE_DIR", STATE_FROM_WORK)
            .env_remove(SESSION_ENV)
            .env_remove(ACTIVATION_TOKEN_ENV);
        cmd
    }

    /// Starts `wolf args` as [`Case::command`] makes it.
    fn spawn(&self, args: &[&str]) -> Child {
        spawn_piped(self.command(args), &format!("wolf {args:?}"))
    }

    /// Runs `wolf args` as [`Case::command`] makes it, with `WOLF_SESSION_ID` set to `session` if
    /// given.
    fn run(&self, args: &[&str], session: Option<&str>) -> Output {
        let mut cmd = self.command(args);
        if let Some(value) = session {
            cmd.env(SESSION_ENV, value);
        }
        run_to_end(cmd, &format!("wolf {args:?}"))
    }
}

/// Runs `cmd` with piped output, killing it and failing after [`RUN_WAIT`].
fn run_to_end(cmd: Command, what: &str) -> Output {
    wait_to_end(spawn_piped(cmd, what), what)
}

/// Spawns `cmd` with stdin null and piped output.
fn spawn_piped(mut cmd: Command, what: &str) -> Child {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("failed to spawn {what}: {e}"))
}

/// Waits for `child` and collects its output, killing it and failing after [`RUN_WAIT`].
fn wait_to_end(mut child: Child, what: &str) -> Output {
    let deadline = Instant::now() + RUN_WAIT;
    while child.try_wait().expect("try_wait failed").is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what} was still running after {RUN_WAIT:?}, so it hangs on its reply.");
        }
        thread::sleep(Duration::from_millis(20));
    }
    child
        .wait_with_output()
        .expect("failed to collect the output")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Asserts `out` exited with `code`, naming `what` and showing stderr.
fn assert_exit(out: &Output, code: i32, what: &str) {
    assert_eq!(
        out.status.code(),
        Some(code),
        "{what} must exit {code}; it exited {:?} (None is a signal, 101 a panic). stderr:\n{}",
        out.status,
        stderr(out)
    );
}

/// Asserts `out` exited 0 with nothing on stdout.
fn assert_taken_exit(out: &Output, what: &str) {
    assert_exit(out, 0, what);
    assert!(
        out.stdout.is_empty(),
        "{what} must print nothing on stdout; it printed {:?}.",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// Asserts `out` is a refusal: exit 2 with a message on stderr.
fn assert_refusal(out: &Output, what: &str) {
    assert_exit(out, 2, what);
    assert!(
        !stderr(out).trim().is_empty(),
        "{what} must say why on stderr; stderr is empty."
    );
}

/// Asserts nobody connected to `listener` since it was bound.
fn assert_no_connection(listener: &UnixListener, what: &str) {
    listener
        .set_nonblocking(true)
        .expect("set_nonblocking failed");
    match listener.accept() {
        Err(e) if e.kind() == ErrorKind::WouldBlock => {}
        Err(e) => panic!("accept on the raw listener failed: {e}"),
        Ok(_) => panic!(
            "{what} connected to the app; a refusal must exit 2 before connecting, and this one \
             exited 2 only because no reply came."
        ),
    }
}

/// Serves one connection on `listener`: reads the request, writes `replies` as JSON lines, and
/// closes. Returns the request, or `None` when nobody connected within [`SERVE_WAIT`].
fn serve_once(listener: UnixListener, replies: Vec<OpenReply>) -> JoinHandle<Option<OpenRequest>> {
    thread::spawn(move || {
        let value = serve_line(&listener, replies)?;
        assert_eq!(
            value.get("command").and_then(Value::as_str),
            Some("open-file"),
            "wolf must send an open-file request naming its command; it sent {value}, which a \
             listener answers bad-request."
        );
        let request: OpenRequest = serde_json::from_value(value.clone())
            .unwrap_or_else(|e| panic!("wolf sent {value}, which is not an OpenRequest: {e}"));
        Some(request)
    })
}

/// Serves one connection on `listener` as [`serve_once`] does, returning the request line as
/// the JSON object `wolf` sent, every key it holds included.
fn serve_object_once(listener: UnixListener, replies: Vec<OpenReply>) -> JoinHandle<Option<Value>> {
    thread::spawn(move || serve_line(&listener, replies))
}

/// Accepts one connection on `listener`, reads its request line as JSON, writes `replies` as
/// JSON lines and closes. `None` when nobody connected within [`SERVE_WAIT`].
fn serve_line(listener: &UnixListener, replies: Vec<OpenReply>) -> Option<Value> {
    listener
        .set_nonblocking(true)
        .expect("set_nonblocking failed");
    let deadline = Instant::now() + SERVE_WAIT;
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    };
    // An accepted socket inherits the listener's O_NONBLOCK on macOS.
    stream
        .set_nonblocking(false)
        .expect("set_nonblocking failed");
    stream
        .set_read_timeout(Some(SERVE_WAIT))
        .expect("set_read_timeout failed");
    let mut line = String::new();
    BufReader::new(&stream)
        .read_line(&mut line)
        .expect("reading the request line failed");
    let value: Value = serde_json::from_str(&line)
        .unwrap_or_else(|e| panic!("wolf sent {line:?}, which is not JSON: {e}"));
    for reply in replies {
        let text = serde_json::to_string(&reply).expect("an OpenReply serializes");
        // wolf may already have hung up after a final reply.
        let _ = stream.write_all(format!("{text}\n").as_bytes());
    }
    Some(value)
}

fn served<T>(handle: JoinHandle<Option<T>>, what: &str) -> T {
    match handle.join() {
        Ok(Some(request)) => request,
        Ok(None) => panic!("{what} never connected to the app."),
        Err(payload) => {
            let why = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("a panic with no message");
            panic!("the raw listener serving {what} panicked: {why}")
        }
    }
}

fn plain(path: Option<PathBuf>, session_id: Option<SessionId>) -> OpenRequest {
    OpenRequest {
        path,
        wait: false,
        session_id,
        ..OpenRequest::default()
    }
}

#[test]
fn wolf_alone_activates() {
    let case = new_case();
    let listener = case.listen();
    let out = case.run(&[], None);
    assert_taken_exit(&out, "wolf with no arguments");
    assert_eq!(
        listener.drain_requests(),
        vec![plain(None, None)],
        "wolf with no arguments must send a request with no path, no wait and no tab ID; a path \
         means it sent its working directory."
    );
}

#[test]
fn a_relative_path_resolves_against_the_working_directory() {
    let case = new_case();
    let listener = case.listen();
    std::fs::create_dir(case.work.join("proj")).expect("failed to create proj");

    let out = case.run(&["proj"], None);
    assert_taken_exit(&out, "wolf proj");
    let out = case.run(&["notes/a.md"], None);
    assert_taken_exit(&out, "wolf notes/a.md");

    let drained = listener.drain_requests();
    assert_eq!(
        drained,
        vec![
            plain(Some(case.work.join("proj")), None),
            plain(Some(case.work.join("notes/a.md")), None),
        ],
        "a relative path must be sent made absolute against wolf's working directory {}; a \
         relative path means it was sent unresolved.",
        case.work.display()
    );
    assert_eq!(
        drained[0].target(),
        OpenTarget::Directory(case.work.join("proj")),
        "an existing directory is a Directory."
    );
    assert_eq!(
        drained[1].target(),
        OpenTarget::File(case.work.join("notes/a.md")),
        "a path that does not exist is a File."
    );
}

/// SX6. With no session server under the state dir, `wolf f.md` sends the application its
/// `WOLF_SESSION_ID`, as the lowercase `session_id` of the request line when the variable holds an
/// ID, and `null` otherwise.
#[test]
fn wolf_session_id_is_sent_when_no_server_answers() {
    let id = SessionId::random();
    let lower = Value::from(id.to_string());
    let rows: [(&str, Option<String>, Value); 4] = [
        (
            "a well-formed WOLF_SESSION_ID",
            Some(id.to_string()),
            lower.clone(),
        ),
        (
            "an uppercase WOLF_SESSION_ID",
            Some(id.to_string().to_uppercase()),
            lower,
        ),
        (
            "a malformed WOLF_SESSION_ID",
            Some("not-a-session-id".to_owned()),
            Value::Null,
        ),
        ("no WOLF_SESSION_ID", None, Value::Null),
    ];
    for (what, value, expected) in rows {
        let what = format!("wolf f.md with {what} and no session server");
        let case = new_case();
        let server = serve_object_once(case.raw(), vec![OpenReply::Taken]);
        let out = case.run(&["f.md"], value.as_deref());
        let object = served(server, &what);
        assert_taken_exit(&out, &what);
        assert_eq!(
            object.get("session_id"),
            Some(&expected),
            "{what} must send session_id {expected}: a well-formed value lowercase, a malformed \
             one as null, as if unset. None means no session_id key; it sent {object}"
        );
    }
}

#[test]
fn refused_invocations_exit_2_before_connecting() {
    let rows: [&[&str]; 7] = [
        &["--wait"],
        &["--wait", "proj"],
        &["a.md", "b.md"],
        &["--bogus"],
        &["-"],
        &[""],
        &["--wait", "--wait", "f.md"],
    ];
    for args in rows {
        let case = new_case();
        std::fs::create_dir(case.work.join("proj")).expect("failed to create proj");
        let raw = case.raw();
        let what = format!("wolf {args:?}");
        let out = case.run(args, None);
        assert_refusal(&out, &what);
        assert_no_connection(&raw, &what);
    }
}

#[test]
fn double_dash_ends_the_options() {
    let case = new_case();
    let listener = case.listen();
    let out = case.run(&["--", "-x.md"], None);
    assert_taken_exit(&out, "wolf -- -x.md");
    let out = case.run(&["--", "--wait"], None);
    assert_taken_exit(&out, "wolf -- --wait");
    assert_eq!(
        listener.drain_requests(),
        vec![
            plain(Some(case.work.join("-x.md")), None),
            plain(Some(case.work.join("--wait")), None),
        ],
        "after --, an argument starting with - is a path."
    );
}

#[test]
fn nothing_listening_exits_2() {
    let sibling = env().bin.with_file_name("wolf-gnome");
    assert!(
        !sibling.exists(),
        "the premise fails: {} exists beside the copied wolf, so on Linux wolf would start it \
         instead of saying Wolf is not running.",
        sibling.display()
    );
    let case = new_case();
    std::fs::create_dir_all(&case.state).expect("failed to create the state dir");
    let out = case.run(&["f.md"], None);
    assert_refusal(&out, "wolf f.md with no socket");
    assert!(
        stderr(&out).to_lowercase().contains("not running"),
        "with nothing listening, wolf must say Wolf is not running; stderr reads:\n{}",
        stderr(&out)
    );

    let stale = new_case();
    drop(stale.raw());
    let out = stale.run(&["f.md"], None);
    assert_refusal(&out, "wolf f.md with a stale socket");
    assert!(
        stderr(&out).to_lowercase().contains("not running"),
        "with a stale socket, wolf must say Wolf is not running; stderr reads:\n{}",
        stderr(&out)
    );
}

/// The variable naming the file the fake `wolf-gnome` appends its launch record to.
#[cfg(target_os = "linux")]
const LAUNCH_LOG_ENV: &str = "WOLF_TEST_LAUNCH_LOG";

/// A stand-in for the app: one record of four lines per launch, written by one `printf`.
#[cfg(target_os = "linux")]
const FAKE_GNOME: &str = r#"#!/bin/sh
printf '%s\n%s\n%s\n%s\n' "$(pwd -P)" "${WOLF_STATE_DIR-}" "${WOLF_SESSION_ID-unset}" "$#" \
  >> "$WOLF_TEST_LAUNCH_LOG"
"#;

/// The lines of the launch log at `log` once they make whole records, waiting a little for
/// the last `printf` to land.
#[cfg(target_os = "linux")]
fn launch_records(log: &Path) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let text = std::fs::read_to_string(log).unwrap_or_default();
        let lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let whole = text.ends_with('\n') && !lines.is_empty() && lines.len().is_multiple_of(4);
        if whole || Instant::now() >= deadline {
            return lines;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_missing_listener_starts_the_wolf_gnome_beside_it() {
    let case = new_case();
    let case_dir = case.work.parent().expect("a case's work dir has a parent");
    let wolf = copy_wolf(&env().bin, &case_dir.join("bin"));
    let gnome = wolf.with_file_name("wolf-gnome");
    write_executable(&gnome, FAKE_GNOME.as_bytes());
    let log = case_dir.join("launch.log");
    let id = SessionId::random();

    let what = "wolf f.md with nothing listening and a wolf-gnome beside it";
    let mut cmd = Command::new(&wolf);
    cmd.arg("f.md")
        .current_dir(&case.work)
        .env("WOLF_STATE_DIR", STATE_FROM_WORK)
        .env(SESSION_ENV, id.to_string())
        .env_remove(ACTIVATION_TOKEN_ENV)
        .env(LAUNCH_LOG_ENV, &log);
    let mut child = spawn_piped(cmd, what);
    let deadline = Instant::now() + RUN_WAIT;
    while !log.exists() {
        if child.try_wait().expect("try_wait failed").is_some() {
            let out = wait_to_end(child, what);
            panic!(
                "{what} exited {:?} without starting the wolf-gnome beside it, so Linux has no \
                 launcher, or it applies none under a non-empty WOLF_STATE_DIR. stderr:\n{}",
                out.status,
                stderr(&out)
            );
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what} started no wolf-gnome within {RUN_WAIT:?}.");
        }
        thread::sleep(Duration::from_millis(20));
    }

    // The launched app listens where the command connects, as the real one would.
    let listener = case.listen();
    let out = wait_to_end(child, what);
    assert_taken_exit(&out, what);
    assert_eq!(
        listener.drain_requests(),
        vec![plain(Some(case.work.join("f.md")), Some(id))],
        "{what} must send its request, with its own session ID, to the listener bound after the \
         launch; an empty queue means it gave up before retrying."
    );

    let lines = launch_records(&log);
    assert_eq!(
        lines.len(),
        4,
        "the fake wolf-gnome must have been started once, writing one four-line record; it \
         wrote {lines:?}. More means wolf started it again on a retry."
    );
    assert_eq!(
        lines[0],
        "/",
        "the app must start in /, so its restore adds no window for the command's directory; \
         it started in {:?}, the command's working directory if that is {}.",
        lines[0],
        case.work.display()
    );
    let state = Path::new(&lines[1]);
    assert!(
        state.is_absolute(),
        "the app must get WOLF_STATE_DIR made absolute, since it starts in another directory; \
         it got {:?}, unchanged if that is {STATE_FROM_WORK}.",
        lines[1]
    );
    let expected = std::fs::canonicalize(env().base.join(&case.state))
        .expect("the case's state dir exists once bound");
    assert_eq!(
        std::fs::canonicalize(state).ok().as_deref(),
        Some(expected.as_path()),
        "the app's WOLF_STATE_DIR {:?} must name the command's state dir, resolved against the \
         command's working directory and not the app's.",
        lines[1]
    );
    assert_eq!(
        lines[2], "unset",
        "the app belongs to no session, so WOLF_SESSION_ID must be removed from its \
         environment; it got {:?}, the command's {id} if they match.",
        lines[2]
    );
    assert_eq!(
        lines[3], "0",
        "the app must be started with no arguments, since requests come over the socket; it got \
         {} arguments.",
        lines[3]
    );
}

#[test]
fn an_over_long_socket_path_exits_2_naming_the_limit() {
    let base = &env().base;
    let name = |len: usize, fill: char| {
        let mut name = String::from("wolfstate");
        while name.len() < len {
            name.push(fill);
        }
        name
    };
    let run_in_base = |state: &str, args: &[&str]| {
        let mut cmd = Command::new(&env().bin);
        cmd.args(args)
            .current_dir(base)
            .env("WOLF_STATE_DIR", state)
            .env_remove(SESSION_ENV);
        run_to_end(cmd, &format!("wolf {args:?} with WOLF_STATE_DIR={state}"))
    };

    // The control: a 103-byte socket path works end to end.
    let at_limit = name(DIR_AT_LIMIT, 'y');
    let listener = OpenListener::bind(Path::new(&at_limit), Arc::new(|| {}))
        .unwrap_or_else(|e| panic!("binding a 103-byte socket path failed: {e:?}"));
    let out = run_in_base(&at_limit, &["/abs/limit.md"]);
    assert_taken_exit(&out, "wolf with a 103-byte socket path");
    assert_eq!(
        listener.drain_requests(),
        vec![plain(Some(PathBuf::from("/abs/limit.md")), None)]
    );

    let over = name(DIR_AT_LIMIT + 1, 'z');
    let out = run_in_base(&over, &["/abs/over.md"]);
    assert_refusal(&out, "wolf with a 104-byte socket path");
    let message = stderr(&out)
        .replace(&base.display().to_string(), "")
        .replace(&over, "");
    assert!(
        message.contains("103"),
        "wolf must name the 103-byte limit when the socket path is over it; stderr, without the \
         paths, reads:\n{message}"
    );
}

#[test]
fn wait_outcomes_set_the_exit_status() {
    let rows: [(&str, Vec<OpenReply>, i32); 5] = [
        (
            "Taken, WaitEnded 0",
            vec![OpenReply::Taken, OpenReply::WaitEnded { status: 0 }],
            0,
        ),
        (
            "Taken, WaitEnded 1",
            vec![OpenReply::Taken, OpenReply::WaitEnded { status: 1 }],
            1,
        ),
        (
            "Taken, WaitEnded 3",
            vec![OpenReply::Taken, OpenReply::WaitEnded { status: 3 }],
            1,
        ),
        ("Taken, then EOF", vec![OpenReply::Taken], 1),
        (
            "Error",
            vec![OpenReply::Error {
                code: ErrorCode::BadRequest,
                message: "no waiting here".to_owned(),
            }],
            2,
        ),
    ];
    for (what, replies, code) in rows {
        let case = new_case();
        let server = serve_once(case.raw(), replies);
        let out = case.run(&["--wait", "f.md"], None);
        let request = served(server, &format!("wolf --wait f.md answered {what}"));
        assert_eq!(
            request,
            OpenRequest {
                path: Some(case.work.join("f.md")),
                wait: true,
                session_id: None,
                ..OpenRequest::default()
            },
            "wolf --wait f.md must send its absolute path with wait set."
        );
        assert_exit(
            &out,
            code,
            &format!(
                "wolf --wait f.md answered {what} (0 for a wait that ended 0, 1 for any other \
                 end or a close after Taken, 2 for a refusal)"
            ),
        );
        if code == 2 {
            assert!(
                stderr(&out).contains("no waiting here"),
                "a refusal's message must reach stderr; it reads:\n{}",
                stderr(&out)
            );
        }
    }
}

#[test]
fn no_taken_reply_exits_2() {
    let marker = "refusal marker";
    let rows: [(&str, Vec<OpenReply>); 2] = [
        ("a close before any reply", vec![]),
        (
            "Error",
            vec![OpenReply::Error {
                code: ErrorCode::BadRequest,
                message: marker.to_owned(),
            }],
        ),
    ];
    for (what, replies) in rows {
        let refused = !replies.is_empty();
        let case = new_case();
        let server = serve_once(case.raw(), replies);
        let out = case.run(&["f.md"], None);
        let what = format!("wolf f.md answered {what}");
        served(server, &what);
        assert_refusal(&out, &what);
        if refused {
            assert!(
                stderr(&out).contains(marker),
                "a refusal's message must reach stderr; it reads:\n{}",
                stderr(&out)
            );
        }
    }
}

/// The one request `listener` takes from the running `child`, polled for up to [`RUN_WAIT`]. Kills
/// `child` and fails when it exits first or nothing is queued in time.
fn drain_wait(listener: &OpenListener, child: &mut Child, what: &str) -> TakenRequest {
    let deadline = Instant::now() + RUN_WAIT;
    loop {
        let mut taken = listener.drain_taken();
        if !taken.is_empty() {
            assert_eq!(
                taken.len(),
                1,
                "{what} must queue one request; the drain holds {taken:?}."
            );
            return taken.remove(0);
        }
        if let Some(status) = child.try_wait().expect("try_wait failed") {
            let mut err = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                let _ = std::io::Read::read_to_string(&mut pipe, &mut err);
            }
            panic!(
                "{what} exited {status} before its request was queued; 2 means it was refused, \
                 by the command or the listener. stderr:\n{err}"
            );
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what} was taken by nothing within {RUN_WAIT:?}.");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Runs `wolf args`, a wait for `f.md`, against `listener` twice: once ended with `end(0)`, which
/// must exit 0, and once dropped, which must exit 1. Each must drain holding its `OpenWait`.
fn assert_waits_end(case: &Case, listener: &OpenListener, args: &[&str]) {
    let rows: [(&str, Option<i32>, i32); 2] = [
        ("a wait the app ends with end(0)", Some(0), 0),
        ("a wait the app drops", None, 1),
    ];
    for (what, end, code) in rows {
        let what = format!("wolf {args:?}, {what},");
        let mut child = case.spawn(args);
        let taken = drain_wait(listener, &mut child, &what);
        assert_eq!(
            taken.request,
            OpenRequest {
                path: Some(case.work.join("f.md")),
                wait: true,
                session_id: None,
                ..OpenRequest::default()
            },
            "{what} must send its absolute path with wait set."
        );
        let Some(wait) = taken.wait else {
            let _ = child.kill();
            panic!(
                "{what} must drain holding its OpenWait; None means the listener queued it as a \
                 plain request, so nothing can end the wait."
            );
        };
        match end {
            Some(status) => wait.end(status),
            None => drop(wait),
        }
        let out = wait_to_end(child, &what);
        assert_exit(
            &out,
            code,
            &format!(
                "{what} (0 only for a wait ended with status 0; 1 for a dropped wait, whose Drop \
                 answers 1 or closes the connection)"
            ),
        );
    }
}

#[test]
fn a_wait_against_the_listener_exits_with_its_end() {
    let case = new_case();
    let listener = case.listen();
    assert_waits_end(&case, &listener, &["--wait", "f.md"]);
}

/// The verbs of `specs/wolf-command.md` §1.
const VERBS: &[&str] = &["get", "list", "new", "delete", "open", "close", "focus"];

/// The nouns of `specs/wolf-command.md` §1.
const NOUNS: &[&str] = &["session", "window", "tab", "file"];

/// The global flags of `specs/wolf-command.md` §2, as help writes them.
const GLOBAL_FLAGS: &[&str] = &["-h, --help", "-o, --output", "-H, --host"];

/// The commands of `specs/wolf-command.md` §3, each with its own flags as help writes them,
/// their letters from the flag table of §1.
const COMMANDS: &[(&str, &[&str])] = &[
    ("list-sessions", &[]),
    ("new-session", &["-d, --dir"]),
    ("get-session", &["-s, --session"]),
    ("delete-session", &["-s, --session", "-F, --force"]),
    ("list-windows", &[]),
    ("get-window", &["-W, --window"]),
    ("new-window", &["-s, --session", "-d, --dir"]),
    ("close-window", &["-W, --window"]),
    ("focus-window", &["-W, --window"]),
    ("list-tabs", &["-W, --window"]),
    ("get-tab", &["-t, --tab"]),
    ("new-tab", &["-W, --window", "-s, --session", "-d, --dir"]),
    ("close-tab", &["-t, --tab"]),
    ("focus-tab", &["-t, --tab", "-n, --no-focus-window"]),
    ("open-file", &["-f, --file", "-w, --wait"]),
];

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Runs `wolf args` in a fresh case with a `proj` directory in `work` and a raw listener, with
/// `WOLF_SESSION_ID` set to `session` if given, and asserts it never connected.
fn run_unconnected(args: &[&str], session: Option<&str>, what: &str) -> Output {
    let case = new_case();
    std::fs::create_dir(case.work.join("proj")).expect("failed to create proj");
    let raw = case.raw();
    let mut cmd = case.command(args);
    if let Some(value) = session {
        cmd.env(SESSION_ENV, value);
    }
    let out = run_to_end(cmd, what);
    assert_no_connection(&raw, what);
    out
}

/// Whether `word` stands in `text` as a whole word, a run of letters, digits and `-`.
fn has_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .any(|token| token == word)
}

/// Whether `help` starts with the usage line of `command`, and not of a longer name.
fn is_command_usage(help: &str, command: &str) -> bool {
    help.strip_prefix(&format!("usage: wolf {command}"))
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-'))
}

/// Asserts `out` is text help: exit 0, nothing on stderr, and returns its non-empty stdout.
fn assert_help(out: &Output, what: &str) -> String {
    assert_exit(out, 0, &format!("{what}, which asks for help,"));
    assert!(
        out.stderr.is_empty(),
        "{what} must print help alone, with nothing on stderr; stderr reads:\n{}",
        stderr(out)
    );
    let help = stdout(out);
    assert!(
        !help.trim().is_empty(),
        "{what} must print help on stdout; stdout is empty."
    );
    help
}

/// The exit status `specs/wolf-command.md` §5 gives a failure's `code`.
fn status_of(code: &str) -> i32 {
    match code {
        "wait-failed" | "not-found" | "refused" => 1,
        "usage" | "not-implemented" | "unreachable" | "bad-request" => 2,
        other => panic!("{other} is not an error code of specs/wolf-command.md §5"),
    }
}

/// Stdout of `out`, parsed whole as one JSON object.
fn json_object(out: &Output, what: &str) -> Map<String, Value> {
    let text = stdout(out);
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(object)) => object,
        Ok(other) => panic!("{what} must print one JSON object on stdout; it printed {other}."),
        Err(e) => panic!(
            "{what} must print one JSON object on stdout; it printed {text:?}, which does not \
             parse as one ({e}). Empty means the object went elsewhere, and trailing characters \
             that more than one value was printed. stderr:\n{}",
            stderr(out)
        ),
    }
}

/// Asserts `object` holds exactly `keys`.
fn assert_keys(object: &Map<String, Value>, keys: &[&str], what: &str) {
    let mut got: Vec<&str> = object.keys().map(String::as_str).collect();
    got.sort_unstable();
    let mut want = keys.to_vec();
    want.sort_unstable();
    assert_eq!(
        got, want,
        "{what} must hold exactly the keys {want:?}; it holds {got:?}. A missing key breaks the \
         rule that every key is always present."
    );
}

/// Asserts `out` printed no stderr, as JSON output never does.
fn assert_no_stderr(out: &Output, what: &str) {
    assert!(
        out.stderr.is_empty(),
        "{what} is in JSON output, which writes nothing on stderr; stderr reads:\n{}",
        stderr(out)
    );
}

/// Asserts `out` is a JSON success of `open-file` or the first form: exit 0, stdout one object
/// whose `session`, `window` and `tab` are each `null`, and stderr empty.
fn assert_json_opened(out: &Output, what: &str) {
    assert_exit(out, 0, what);
    let object = json_object(out, what);
    assert_keys(
        &object,
        &["session", "window", "tab"],
        &format!("{what}'s object"),
    );
    for key in ["session", "window", "tab"] {
        assert_eq!(
            object[key],
            Value::Null,
            "{what}'s {key} must be null, since Wolf answers before it places the path; the \
             object is {object:?}."
        );
    }
    assert_no_stderr(out, what);
}

/// Asserts `out` is a JSON failure with `code`: the exit status the code gives, stdout one object
/// holding only `error`, whose keys are `code` and a non-empty `message`, and stderr empty.
/// Returns the message.
fn assert_json_failure(out: &Output, code: &str, what: &str) -> String {
    assert_exit(out, status_of(code), &format!("{what}, a {code} failure,"));
    let object = json_object(out, what);
    assert_keys(&object, &["error"], &format!("{what}'s object"));
    let error = object["error"].as_object().unwrap_or_else(|| {
        panic!(
            "{what}'s error must be an object; it is {}.",
            object["error"]
        )
    });
    assert_keys(error, &["code", "message"], &format!("{what}'s error"));
    assert_eq!(
        error["code"],
        Value::from(code),
        "{what} must fail with the code {code}; its error is {error:?}."
    );
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        !message.is_empty(),
        "{what}'s error must carry a non-empty message string; its error is {error:?}."
    );
    assert_no_stderr(out, what);
    message.to_owned()
}

/// Asserts stdout of `out` is laid out as two-space indented JSON: a newline at the end, `{` as
/// the first line and `}` as the last, and each line between indented two spaces per level of
/// nesting, an object's `{` or an array's `[` opening one, then `"`, `{`, `}` or `]`.
fn assert_two_space_layout(out: &Output, what: &str) {
    let text = stdout(out);
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        text.ends_with('\n')
            && lines.len() >= 2
            && lines[0] == "{"
            && lines[lines.len() - 1] == "}",
        "{what} must print its object across lines, from a line `{{` to a line `}}`, ending in a \
         newline; it printed {text:?}. One line means it is not indented."
    );
    let mut depth: usize = 1;
    for line in &lines[1..lines.len() - 1] {
        let body = line.trim_start_matches(' ');
        let closes = body.starts_with('}') || body.starts_with(']');
        if closes {
            depth = depth.saturating_sub(1);
        }
        let indent = line.len() - body.len();
        assert!(
            indent == 2 * depth && (body.starts_with('"') || body.starts_with('{') || closes),
            "{what}'s line {line:?} is at nesting level {depth}, so it must start with {} spaces \
             then `\"`, `{{`, `}}` or `]`; it has {indent}. The whole output:\n{text}",
            2 * depth
        );
        if body.ends_with('{') || body.ends_with('[') {
            depth += 1;
        }
    }
}

/// `specs/wolf-command.md` §1: a verb joined to a noun, singular or plural, that is not a command
/// is a usage error, never a path, wherever it stands as a bare argument.
#[test]
fn reserved_words_are_never_paths() {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for verb in VERBS {
        for noun in NOUNS {
            for plural in ["", "s"] {
                let word = format!("{verb}-{noun}{plural}");
                if !COMMANDS.iter().any(|(command, _)| *command == word) {
                    rows.push(vec![word]);
                }
            }
        }
    }
    rows.push(vec!["--wait".to_owned(), "get-tabs".to_owned()]);
    for row in rows {
        let args: Vec<&str> = row.iter().map(String::as_str).collect();
        let word = args[args.len() - 1];
        let what = format!("wolf {args:?}");
        let out = run_unconnected(&args, None, &what);
        assert_exit(&out, 2, &format!("{what}, a reserved word,"));
        assert!(
            stderr(&out).contains(word),
            "{what} must be refused naming the reserved word {word}; stderr reads:\n{}",
            stderr(&out)
        );
    }
}

/// A reserved word or `help` opens as a path when written as one: after `./`, after `--`, or as
/// the value of `--file`.
#[test]
fn a_reserved_word_or_help_written_as_a_path_opens() {
    let case = new_case();
    let listener = case.listen();
    let rows: [(&[&str], &str); 6] = [
        (&["./list-tabs"], "list-tabs"),
        (&["--", "list-tabs"], "list-tabs"),
        (&["./help"], "help"),
        (&["--", "help"], "help"),
        (&["open-file", "--file", "list-tabs"], "list-tabs"),
        (&["open-file", "--file", "help"], "help"),
    ];
    for (args, name) in rows {
        let what = format!("wolf {args:?}");
        let out = case.run(args, None);
        assert_taken_exit(&out, &what);
        assert_eq!(
            listener.drain_requests(),
            vec![plain(Some(case.work.join(name)), None)],
            "{what} must open {name} in its working directory; an empty queue means it printed \
             help or was refused instead."
        );
    }
}

#[test]
fn help_lists_every_command_and_the_global_flags() {
    for args in [&["help"][..], &["-h"], &["--help"]] {
        let what = format!("wolf {args:?}");
        let out = run_unconnected(args, None, &what);
        let help = assert_help(&out, &what);
        for (command, _) in COMMANDS {
            assert!(
                has_word(&help, command),
                "{what} must list every command; {command} is missing from:\n{help}"
            );
        }
        for flag in GLOBAL_FLAGS.iter().chain(&["-w, --wait"]) {
            assert!(
                help.contains(flag),
                "{what} must list the global flags and --wait, each as `-x, --long`; {flag:?} is \
                 missing from:\n{help}"
            );
        }
    }
}

/// V15. The help names no `internal-` command, which no user runs.
#[test]
fn help_names_no_internal_command() {
    for args in [&["help"][..], &["--help"]] {
        let what = format!("wolf {args:?}");
        let out = run_unconnected(args, None, &what);
        let help = assert_help(&out, &what);
        assert!(
            !help.contains("internal-"),
            "{what} must name no internal- command, which is outside the grammar and its help; \
             it printed:\n{help}"
        );
    }
}

#[test]
fn each_command_help_names_its_flags() {
    for (command, flags) in COMMANDS {
        for ask in ["help", "--help"] {
            let args = [*command, ask];
            let what = format!("wolf {args:?}");
            let out = run_unconnected(&args, None, &what);
            let help = assert_help(&out, &what);
            assert!(
                is_command_usage(&help, command),
                "{what} must print {command}'s help, starting `usage: wolf {command}`; the \
                 general help, or another command's, means the command was not read. It \
                 printed:\n{help}"
            );
            for flag in flags.iter().chain(GLOBAL_FLAGS) {
                assert!(
                    help.contains(flag),
                    "{what} must list {command}'s flags and the global ones, each as \
                     `-x, --long`; {flag:?} is missing from:\n{help}"
                );
            }
        }
    }
}

#[test]
fn help_wins_over_a_usage_error() {
    let u = TabId::random().to_string();
    let u = u.as_str();
    let rows: [(&[&str], Option<&str>); 5] = [
        (&["get-tab", "--tab", u, "extra", "help"], Some("get-tab")),
        (&["get-tab", "--tab", "nope", "-h"], Some("get-tab")),
        (&["list-tab", "help"], None),
        (&["a.md", "b.md", "help"], None),
        (&["-o", "yaml", "help"], None),
    ];
    for (args, command) in rows {
        let what = format!("wolf {args:?}");
        let out = run_unconnected(args, None, &what);
        let help = assert_help(
            &out,
            &format!("{what}, where help wins over a usage error,"),
        );
        if let Some(command) = command {
            assert!(
                is_command_usage(&help, command),
                "{what} must print {command}'s help, since its first argument names it; it \
                 printed:\n{help}"
            );
        }
    }
}

#[test]
fn usage_errors_answer_usage_before_connecting() {
    let u = TabId::random().to_string();
    let u = u.as_str();
    let rows: [&[&str]; 17] = [
        &["get-tab", "-o", "json", "--tab", u, "extra"],
        &["get-tab", "-o", "json"],
        &["get-tab", "-o", "json", "--tab", "0123abcd"],
        &["get-tab", "-o", "json", "--tab", u, "--tab", u],
        &["list-tabs", "-o", "json", "--file", "x.md"],
        &["open-file", "-o", "json"],
        &["open-file", "-o", "json", "--file"],
        &["new-tab", "-o", "json", "--session", u, "--dir", "proj"],
        &["-o", "json", "-H", "host"],
        &["list-windows", "-o", "json", "-H", "host"],
        &["new-tab", "-o", "json", "-H", "host"],
        &["-o", "json", "--wait=yes", "f.md"],
        &["open-file", "-o", "json", "-ff.md"],
        &["get-session", "-o", "json"],
        &["open-file", "-o", "json", "--file", "proj", "--wait"],
        &["open-file", "-o", "json", "--", "f.md"],
        &["-o", "json", "--bogus"],
    ];
    for args in rows {
        let what = format!("wolf {args:?}");
        let out = run_unconnected(args, None, &what);
        assert_json_failure(&out, "usage", &what);
    }

    let what = "wolf -o yaml f.md";
    let out = run_unconnected(&["-o", "yaml", "f.md"], None, what);
    assert_refusal(
        &out,
        &format!("{what}, whose usage error is reported as text,"),
    );
}

#[test]
fn json_output_is_one_object_indented_by_two_spaces_with_every_key() {
    assert!(
        serde_json::from_str::<Value>("{}\n{}\n").is_err(),
        "premise: serde_json must refuse a second value after the first; it parsed two, so one \
         parse cannot show stdout holds one object."
    );
    let case = new_case();
    let listener = case.listen();
    let file = Some(case.work.join("f.md"));
    let rows: [(&[&str], Option<PathBuf>); 5] = [
        (&["-o", "json", "f.md"], file.clone()),
        (&["--output", "json", "f.md"], file.clone()),
        (&["--output=json", "f.md"], file.clone()),
        (&["open-file", "-o", "json", "--file", "f.md"], file),
        (&["-o", "json"], None),
    ];
    for (args, path) in rows {
        let what = format!("wolf {args:?}");
        let out = case.run(args, None);
        assert_json_opened(&out, &what);
        assert_two_space_layout(&out, &what);
        assert_eq!(
            listener.drain_requests(),
            vec![plain(path, None)],
            "{what} must send its request as the text output does."
        );
    }

    let what = "wolf -o json list-tab";
    let out = case.run(&["-o", "json", "list-tab"], None);
    assert_json_failure(&out, "usage", what);
    assert_two_space_layout(&out, what);

    let what = "wolf -o json help";
    let out = case.run(&["-o", "json", "help"], None);
    assert_exit(&out, 0, what);
    let object = json_object(&out, what);
    assert_keys(&object, &["help"], &format!("{what}'s object"));
    assert!(
        object["help"].as_str().is_some_and(|help| !help.is_empty()),
        "{what}'s help must be the help's text, a non-empty string; it is {}.",
        object["help"]
    );
    assert_no_stderr(&out, what);
    assert_two_space_layout(&out, what);

    assert_eq!(
        listener.drain_requests(),
        Vec::new(),
        "neither a usage error nor help may send a request."
    );
}

#[test]
fn text_output_is_silent_on_success_and_says_why_on_failure() {
    let case = new_case();
    let listener = case.listen();
    let what = "wolf -o text f.md";
    let out = case.run(&["-o", "text", "f.md"], None);
    assert_taken_exit(&out, what);
    assert!(
        out.stderr.is_empty(),
        "{what} must print nothing on success; stderr reads:\n{}",
        stderr(&out)
    );
    assert_eq!(
        listener.drain_requests(),
        vec![plain(Some(case.work.join("f.md")), None)],
        "{what} must send its request."
    );

    let rows: [(&[&str], &str); 3] = [
        (&["-o", "text", "list-tab"], "usage: wolf [--wait] [PATH]"),
        (&["--bogus"], "usage: wolf [--wait] [PATH]"),
        (&["open-file"], "usage: wolf open-file"),
    ];
    for (args, usage) in rows {
        let what = format!("wolf {args:?}");
        let out = case.run(args, None);
        assert_exit(&out, 2, &format!("{what}, a usage error,"));
        assert!(
            out.stdout.is_empty(),
            "{what} must print nothing on stdout when it fails; it printed {:?}.",
            stdout(&out)
        );
        let text = stderr(&out);
        assert!(
            text.starts_with("wolf: ") && text.contains(usage),
            "{what} must print `wolf: ` and its message on stderr, then the usage line \
             {usage:?}; stderr reads:\n{text}"
        );
    }
    assert_eq!(
        listener.drain_requests(),
        Vec::new(),
        "a usage error must send no request."
    );
}

#[test]
fn failures_carry_the_code_their_exit_status_follows() {
    let marker = "bad-request marker";
    let wait = ["-o", "json", "--wait", "f.md"];
    let open = ["-o", "json", "f.md"];
    /// What the app answers, the arguments, the replies, and the failure code, if any.
    type Row<'a> = (&'a str, &'a [&'a str], Vec<OpenReply>, Option<&'a str>);
    let rows: [Row; 6] = [
        (
            "Taken, WaitEnded 0",
            &wait,
            vec![OpenReply::Taken, OpenReply::WaitEnded { status: 0 }],
            None,
        ),
        (
            "Taken, WaitEnded 1",
            &wait,
            vec![OpenReply::Taken, OpenReply::WaitEnded { status: 1 }],
            Some("wait-failed"),
        ),
        (
            "Taken, then a close",
            &wait,
            vec![OpenReply::Taken],
            Some("wait-failed"),
        ),
        (
            "Error BadRequest",
            &open,
            vec![OpenReply::Error {
                code: ErrorCode::BadRequest,
                message: marker.to_owned(),
            }],
            Some("bad-request"),
        ),
        (
            "Error NotImplemented",
            &open,
            vec![OpenReply::Error {
                code: ErrorCode::NotImplemented,
                message: "this Wolf does not open files".to_owned(),
            }],
            Some("not-implemented"),
        ),
        (
            "a close before any reply",
            &open,
            vec![],
            Some("unreachable"),
        ),
    ];
    for (answer, args, replies, code) in rows {
        let case = new_case();
        let server = serve_once(case.raw(), replies);
        let out = case.run(args, None);
        let what = format!("wolf {args:?} answered {answer}");
        let request = served(server, &what);
        assert_eq!(
            request,
            OpenRequest {
                path: Some(case.work.join("f.md")),
                wait: args.contains(&"--wait"),
                session_id: None,
                ..OpenRequest::default()
            },
            "{what} must send its absolute path, with wait set only for --wait."
        );
        match code {
            None => assert_json_opened(&out, &what),
            Some(code) => {
                let message = assert_json_failure(&out, code, &what);
                if code == "bad-request" {
                    assert!(
                        message.contains(marker),
                        "{what} must carry the listener's message; its message is {message:?}."
                    );
                }
            }
        }
    }

    let case = new_case();
    std::fs::create_dir_all(&case.state).expect("failed to create the state dir");
    let what = "wolf -o json f.md with nothing listening";
    let out = case.run(&open, None);
    assert_json_failure(&out, "unreachable", what);
}

#[test]
fn open_file_sends_what_wolf_path_sends() {
    let case = new_case();
    let listener = case.listen();
    std::fs::create_dir(case.work.join("proj")).expect("failed to create proj");
    let id = SessionId::random();
    let session = id.to_string();

    for (path, rows) in [
        (
            "f.md",
            [
                &["open-file", "--file", "f.md"][..],
                &["open-file", "-f", "f.md"],
                &["open-file", "--file=f.md"],
            ]
            .as_slice(),
        ),
        ("proj", [&["open-file", "--file", "proj"][..]].as_slice()),
    ] {
        let out = case.run(&[path], Some(session.as_str()));
        assert_taken_exit(&out, &format!("wolf {path}"));
        let expected = listener.drain_requests();
        assert_eq!(
            expected,
            vec![plain(Some(case.work.join(path)), Some(id))],
            "the control: wolf {path} must send its absolute path with no wait and its session ID."
        );
        for args in rows {
            let what = format!("wolf {args:?} with WOLF_SESSION_ID set");
            let out = case.run(args, Some(session.as_str()));
            assert_taken_exit(&out, &what);
            assert_eq!(
                listener.drain_requests(),
                expected,
                "{what} must send what wolf {path} sends: the absolute path, no wait and the \
                 session ID."
            );
        }
    }
}

#[test]
fn open_file_waits_as_wolf_wait_does() {
    let case = new_case();
    let listener = case.listen();
    for args in [
        &["open-file", "--file", "f.md", "--wait"][..],
        &["open-file", "-w", "-f", "f.md"],
        &["-w", "f.md"],
    ] {
        assert_waits_end(&case, &listener, args);
    }
}

/// The IDs of the windows and tabs [`Case::listen_windows`] submits.
struct Submitted {
    w1: WindowId,
    w2: WindowId,
    t1: TabId,
    t2: TabId,
    t3: TabId,
}

impl Case {
    /// A real listener whose store holds W1 `[T1, T2]`, `T2` selected, then W2 `[T3]`, every
    /// tab a core tab with nothing posted, and W2 set focused. Keep the temp dir alive while the
    /// listener answers.
    fn listen_windows(&self) -> (OpenListener, Submitted, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("failed to create the store's temp dir");
        let store = AppStateStore::open(dir.path());
        let ids = Submitted {
            w1: WindowId::random(),
            w2: WindowId::random(),
            t1: TabId::random(),
            t2: TabId::random(),
            t3: TabId::random(),
        };
        let window = |id: WindowId, active_tab: usize, tabs: Vec<TabId>| WindowEntry {
            id,
            frame: Frame {
                x: None,
                y: None,
                width: 800.0,
                height: 600.0,
            },
            active_tab,
            minimized: false,
            tabs: tabs.into_iter().map(TabEntry::Core).collect(),
        };
        store.submit(
            vec![
                window(ids.w1, 1, vec![ids.t1, ids.t2]),
                window(ids.w2, 0, vec![ids.t3]),
            ],
            vec![vec![1, 0], vec![0]],
        );
        store.set_focused(Some(ids.w2));
        let listener = self.listen();
        listener.answer_windows_from(store);
        (listener, ids, dir)
    }
}

/// Asserts `out` is a JSON success printing exactly `expected`: exit 0, stdout that one object,
/// laid out by two spaces, and stderr empty.
fn assert_json_success(out: &Output, expected: &Value, what: &str) {
    assert_exit(out, 0, what);
    let object = Value::Object(json_object(out, what));
    assert_eq!(
        &object, expected,
        "{what} must print exactly {expected}; it printed {object}. A missing or extra key breaks \
         the command's JSON contract."
    );
    assert_no_stderr(out, what);
    assert_two_space_layout(out, what);
}

/// Asserts `out` exited 0 printing exactly `lines` on stdout.
fn assert_lines(out: &Output, lines: &[String], what: &str) {
    assert_exit(out, 0, what);
    let text = stdout(out);
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        lines.iter().map(String::as_str).collect::<Vec<_>>(),
        "{what} must print exactly these lines on stdout; it printed {text:?}. stderr:\n{}",
        stderr(out)
    );
}

/// What the stand-in front-end does with the command it drains.
#[derive(Clone, Copy)]
enum Carry {
    /// Answers `done` with no session and this window and tab.
    Done(Option<WindowId>, Option<TabId>),
    /// Answers `done` with this session, window and tab.
    Attached(SessionId, Option<WindowId>, Option<TabId>),
    /// Answers `fail` with this code.
    Fail(ErrorCode),
    /// Drops the command unanswered.
    Drop,
}

/// Runs `wolf args` against `listener`, which takes window commands, standing in for the
/// front-end: drains the one command it sends, polled for up to [`RUN_WAIT`], answers it as
/// `carry` says, and returns the command and wolf's output. Fails when `wolf` exits first or
/// sends an open request instead.
fn carry_out(
    case: &Case,
    listener: &OpenListener,
    args: &[&str],
    carry: Carry,
) -> (WindowCommand, Output) {
    let what = format!("wolf {args:?}");
    let (carried, out) = carry_out_with(listener, case.command(args), &what, carry);
    (carried.command, out)
}

/// What [`carry_out_with`] drained: the command and the activation token it came with.
struct Carried {
    command: WindowCommand,
    activation_token: Option<String>,
}

/// [`carry_out`] for the `wolf` run `cmd` builds, `what` naming it, returning the activation
/// token its command carried as well.
fn carry_out_with(
    listener: &OpenListener,
    cmd: Command,
    what: &str,
    carry: Carry,
) -> (Carried, Output) {
    let mut child = spawn_piped(cmd, what);
    let deadline = Instant::now() + RUN_WAIT;
    let taken = loop {
        let mut drained = listener.drain_queued();
        if !drained.is_empty() {
            assert_eq!(
                drained.len(),
                1,
                "{what} must queue one command; the drain holds {drained:?}."
            );
            match drained.remove(0) {
                Queued::Command(taken) => break taken,
                Queued::Open(open) => {
                    let _ = child.kill();
                    panic!("{what} must send a window command; it sent the open request {open:?}.")
                }
            }
        }
        if let Some(status) = child.try_wait().expect("try_wait failed") {
            let out = wait_to_end(child, what);
            panic!(
                "{what} exited {status} before its command was queued; 2 means it was refused, by \
                 the command or the listener. stdout:\n{}\nstderr:\n{}",
                stdout(&out),
                stderr(&out)
            );
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what} queued no command within {RUN_WAIT:?}.");
        }
        thread::sleep(Duration::from_millis(20));
    };
    let carried = Carried {
        command: taken.command.clone(),
        activation_token: taken.activation_token.clone(),
    };
    let command = taken.command.clone();
    match carry {
        Carry::Done(window, tab) => taken.done(None, window, tab),
        Carry::Attached(session, window, tab) => taken.done(Some(session), window, tab),
        Carry::Fail(code) => taken.fail(code, format!("the stand-in refuses {command:?}")),
        Carry::Drop => drop(taken),
    }
    (carried, wait_to_end(child, what))
}

/// W1: `list-` and `get-` print the window state the app answers as JSON, each with exactly the
/// keys of `specs/wolf-command.md` §4.
#[test]
fn list_and_get_print_the_window_state_as_json() {
    let case = new_case();
    let (_listener, ids, _dir) = case.listen_windows();
    let Submitted { w1, w2, t1, t2, t3 } = ids;
    let (w1s, w2s) = (w1.to_string(), w2.to_string());
    let t3s = t3.to_string();
    let rows: [(&[&str], Value); 5] = [
        (
            &["list-windows", "-o", "json"],
            json!({ "windows": [
                { "id": w1s, "frontmost": true, "focused": false },
                { "id": w2s, "frontmost": false, "focused": true },
            ] }),
        ),
        (
            &["get-window", "-W", &w1s, "-o", "json"],
            json!({
                "id": w1s,
                "frontmost": true,
                "focused": false,
                "tabs": [
                    { "id": t1.to_string(), "active": false },
                    { "id": t2.to_string(), "active": true },
                ],
            }),
        ),
        (
            &["list-tabs", "-o", "json"],
            json!({ "tabs": [
                { "id": t1.to_string() },
                { "id": t2.to_string() },
                { "id": t3s },
            ] }),
        ),
        (
            &["list-tabs", "-W", &w2s, "-o", "json"],
            json!({ "tabs": [{ "id": t3s }] }),
        ),
        (
            &["get-tab", "-t", &t3s, "-o", "json"],
            json!({ "id": t3s, "session": null, "window": w2s, "active": true }),
        ),
    ];
    for (args, expected) in rows {
        let out = case.run(args, None);
        assert_json_success(&out, &expected, &format!("wolf {args:?}"));
    }
}

/// W2: an ID that names nothing and a refused close each fail with their code, exiting 1.
#[test]
fn a_missing_id_or_a_refusal_exits_1() {
    let case = new_case();
    let (listener, ids, _dir) = case.listen_windows();
    let u = WindowId::random().to_string();
    let what = format!("wolf get-window -W {u} -o json, an ID no window holds,");
    let out = case.run(&["get-window", "-W", &u, "-o", "json"], None);
    let message = assert_json_failure(&out, "not-found", &what);
    assert!(
        message.contains(&u),
        "{what} must name the ID it did not find; its message is {message:?}."
    );

    listener.take_window_commands();
    let w1 = ids.w1.to_string();
    let args = ["close-window", "-W", &w1, "-o", "json"];
    let (command, out) = carry_out(&case, &listener, &args, Carry::Fail(ErrorCode::Refused));
    assert_eq!(
        command,
        WindowCommand::CloseWindow { window: ids.w1 },
        "wolf {args:?} must send close-window naming W1."
    );
    assert_json_failure(
        &out,
        "refused",
        &format!("wolf {args:?}, whose close the app refused,"),
    );
}

/// W3: text output prints one line per row, its ID then each mark that holds.
#[test]
fn list_and_get_print_one_line_per_row() {
    let case = new_case();
    let (_listener, ids, _dir) = case.listen_windows();
    let Submitted { w1, w2, t1, t2, t3 } = ids;
    let (w1s, t3s) = (w1.to_string(), t3.to_string());
    let rows: [(&[&str], Vec<String>); 3] = [
        (
            &["list-windows"],
            vec![format!("{w1} frontmost"), format!("{w2} focused")],
        ),
        (
            &["get-window", "-W", &w1s],
            vec![
                format!("{w1} frontmost"),
                format!("  {t1}"),
                format!("  {t2} active"),
            ],
        ),
        (
            &["get-tab", "-t", &t3s],
            vec![format!("{t3} active"), format!("window {w2}")],
        ),
    ];
    for (args, lines) in rows {
        let out = case.run(args, None);
        assert_lines(&out, &lines, &format!("wolf {args:?}"));
    }
}

/// W4: with nothing listening, `list-` reports no window and `get-`, or `list-tabs` of a window,
/// finds none.
#[test]
fn with_nothing_listening_list_reports_no_window_and_get_none() {
    let case = new_case();
    std::fs::create_dir_all(&case.state).expect("failed to create the state dir");
    let u = WindowId::random().to_string();
    let rows: [(&[&str], Value); 2] = [
        (&["list-windows", "-o", "json"], json!({ "windows": [] })),
        (&["list-tabs", "-o", "json"], json!({ "tabs": [] })),
    ];
    for (args, expected) in rows {
        let out = case.run(args, None);
        assert_json_success(
            &out,
            &expected,
            &format!("wolf {args:?} with nothing listening"),
        );
    }
    let rows: [&[&str]; 3] = [
        &["get-window", "-W", &u, "-o", "json"],
        &["get-tab", "-t", &u, "-o", "json"],
        &["list-tabs", "-W", &u, "-o", "json"],
    ];
    for args in rows {
        let out = case.run(args, None);
        assert_json_failure(
            &out,
            "not-found",
            &format!("wolf {args:?} with nothing listening"),
        );
    }
}

/// Runs `wolf` at `wolf` with `args` beside the fake `wolf-gnome`, failing as soon as a launch
/// record appears in `log`, and returns its output.
#[cfg(target_os = "linux")]
fn run_without_launch(case: &Case, wolf: &Path, log: &Path, args: &[&str]) -> Output {
    let what = format!("wolf {args:?} with nothing listening and a wolf-gnome beside it");
    let mut cmd = Command::new(wolf);
    cmd.args(args)
        .current_dir(&case.work)
        .env("WOLF_STATE_DIR", STATE_FROM_WORK)
        .env_remove(SESSION_ENV)
        .env_remove(ACTIVATION_TOKEN_ENV)
        .env(LAUNCH_LOG_ENV, log);
    let mut child = spawn_piped(cmd, &what);
    let deadline = Instant::now() + RUN_WAIT;
    while child.try_wait().expect("try_wait failed").is_none() {
        if log.exists() || Instant::now() >= deadline {
            let _ = child.kill();
            panic!(
                "{what} started the wolf-gnome beside it, or still ran after {RUN_WAIT:?}; only a \
                 new- command or an open launches Wolf. Launch log exists: {}.",
                log.exists()
            );
        }
        thread::sleep(Duration::from_millis(20));
    }
    let out = wait_to_end(child, &what);
    assert!(
        !log.exists(),
        "{what} exited {:?} having started the wolf-gnome beside it; only a new- command or an \
         open launches Wolf.",
        out.status
    );
    out
}

/// W5: with nothing listening, `list-` and `close-` leave the `wolf-gnome` beside `wolf`
/// unstarted, and `new-window` starts it, then carries out its command on the listener bound
/// after the launch.
#[cfg(target_os = "linux")]
#[test]
fn only_new_commands_start_the_wolf_gnome_beside_it() {
    let case = new_case();
    let case_dir = case.work.parent().expect("a case's work dir has a parent");
    let wolf = copy_wolf(&env().bin, &case_dir.join("bin"));
    write_executable(&wolf.with_file_name("wolf-gnome"), FAKE_GNOME.as_bytes());
    let log = case_dir.join("launch.log");
    std::fs::create_dir_all(&case.state).expect("failed to create the state dir");

    let out = run_without_launch(&case, &wolf, &log, &["list-windows"]);
    assert_exit(&out, 0, "wolf list-windows with nothing listening");
    let u = WindowId::random().to_string();
    let out = run_without_launch(&case, &wolf, &log, &["close-window", "-W", &u]);
    assert_exit(
        &out,
        2,
        "wolf close-window with nothing listening, which cannot reach Wolf,",
    );

    let what = "wolf new-window with nothing listening and a wolf-gnome beside it";
    let mut cmd = Command::new(&wolf);
    cmd.arg("new-window")
        .current_dir(&case.work)
        .env("WOLF_STATE_DIR", STATE_FROM_WORK)
        .env_remove(SESSION_ENV)
        .env_remove(ACTIVATION_TOKEN_ENV)
        .env(LAUNCH_LOG_ENV, &log);
    let mut child = spawn_piped(cmd, what);
    let deadline = Instant::now() + RUN_WAIT;
    while !log.exists() {
        if child.try_wait().expect("try_wait failed").is_some() {
            let out = wait_to_end(child, what);
            panic!(
                "{what} exited {:?} without starting the wolf-gnome beside it, so new-window \
                 does not launch Wolf. stderr:\n{}",
                out.status,
                stderr(&out)
            );
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what} started no wolf-gnome within {RUN_WAIT:?}.");
        }
        thread::sleep(Duration::from_millis(20));
    }

    // The launched app listens where the command connects, as the real one would.
    let listener = case.listen();
    listener.take_window_commands();
    let (w, t) = (WindowId::random(), TabId::random());
    let taken = loop {
        if let Some(Queued::Command(taken)) = listener.drain_queued().into_iter().next() {
            break taken;
        }
        if child.try_wait().expect("try_wait failed").is_some() {
            let out = wait_to_end(child, what);
            panic!(
                "{what} exited {:?} before the listener bound after the launch took its command; \
                 it gave up before retrying. stderr:\n{}",
                out.status,
                stderr(&out)
            );
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what} queued no command within {RUN_WAIT:?}.");
        }
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(
        taken.command,
        WindowCommand::NewWindow {
            session: None,
            dir: None,
            machine: None,
        },
        "{what} must send new-window to the listener bound after the launch."
    );
    taken.done(None, Some(w), Some(t));
    let out = wait_to_end(child, what);
    assert_lines(&out, &[w.to_string()], what);
    assert_eq!(
        launch_records(&log).len(),
        4,
        "{what} must start the fake wolf-gnome once, writing one four-line record; more means it \
         started it again on a retry."
    );
}

/// W6: `new-`, `close-` and `focus-` send their command, built from their flags, to the front-end
/// and print what it answers, each with the keys `specs/wolf-command.md` §4 gives it.
#[test]
fn new_close_and_focus_reach_the_front_end() {
    let case = new_case();
    let listener = case.listen();
    listener.take_window_commands();
    let (w, t) = (WindowId::random(), TabId::random());
    let (ws, ts) = (w.to_string(), t.to_string());

    let args = ["new-window", "-o", "json"];
    let (command, out) = carry_out(&case, &listener, &args, Carry::Done(Some(w), Some(t)));
    assert_eq!(
        command,
        WindowCommand::NewWindow {
            session: None,
            dir: None,
            machine: None,
        },
        "wolf {args:?}'s command"
    );
    assert_json_success(
        &out,
        &json!({ "session": null, "window": ws, "tab": ts }),
        &format!("wolf {args:?}"),
    );

    let args = ["new-window"];
    let (_, out) = carry_out(&case, &listener, &args, Carry::Done(Some(w), Some(t)));
    assert_lines(
        &out,
        std::slice::from_ref(&ws),
        "wolf new-window, which prints the new window's ID,",
    );

    let args = ["new-tab", "-W", &ws];
    let (command, out) = carry_out(&case, &listener, &args, Carry::Done(Some(w), Some(t)));
    assert_eq!(
        command,
        WindowCommand::NewTab {
            window: Some(w),
            session: None,
            dir: None,
            machine: None,
        },
        "wolf {args:?} must send new-tab naming its --window."
    );
    assert_lines(
        &out,
        std::slice::from_ref(&ts),
        "wolf new-tab, which prints the new tab's ID,",
    );

    let args = ["close-window", "-W", &ws, "-o", "json"];
    let (command, out) = carry_out(&case, &listener, &args, Carry::Done(Some(w), None));
    assert_eq!(
        command,
        WindowCommand::CloseWindow { window: w },
        "wolf {args:?} must send close-window naming its --window."
    );
    assert_json_success(&out, &json!({ "window": ws }), &format!("wolf {args:?}"));

    let args = ["close-tab", "-t", &ts, "-o", "json"];
    let (command, out) = carry_out(&case, &listener, &args, Carry::Done(Some(w), Some(t)));
    assert_eq!(
        command,
        WindowCommand::CloseTab { tab: t },
        "wolf {args:?} must send close-tab naming its --tab."
    );
    assert_json_success(
        &out,
        &json!({ "window": ws, "tab": ts }),
        &format!("wolf {args:?}"),
    );

    for (args, focus_window) in [
        (&["focus-tab", "-t", ts.as_str(), "-n"][..], false),
        (&["focus-tab", "-t", ts.as_str()], true),
    ] {
        let (command, out) = carry_out(&case, &listener, args, Carry::Done(Some(w), Some(t)));
        assert_eq!(
            command,
            WindowCommand::FocusTab {
                tab: t,
                focus_window
            },
            "wolf {args:?} must send focus-tab with focus_window {focus_window}: false under \
             --no-focus-window, true without it."
        );
        assert_exit(&out, 0, &format!("wolf {args:?}"));
    }

    let args = ["focus-window", "-W", &ws, "-o", "json"];
    let (_, out) = carry_out(&case, &listener, &args, Carry::Drop);
    assert_json_failure(
        &out,
        "unreachable",
        &format!("wolf {args:?}, whose command the app dropped unanswered,"),
    );
}

/// TK1: `wolf` sends the `XDG_ACTIVATION_TOKEN` it was started with on a window command and on
/// an open request, and sends none when the variable is unset.
#[test]
fn wolf_passes_on_its_activation_token() {
    let case = new_case();
    let listener = case.listen();
    listener.take_window_commands();
    let token = format!("wolf-test-token-{}", TabId::random());
    let w = WindowId::random();
    let ws = w.to_string();
    let args = ["focus-window", "-W", ws.as_str()];

    let what = format!("wolf {args:?} with {ACTIVATION_TOKEN_ENV}={token}");
    let mut cmd = case.command(&args);
    cmd.env(ACTIVATION_TOKEN_ENV, &token);
    let (carried, out) = carry_out_with(&listener, cmd, &what, Carry::Done(Some(w), None));
    assert_exit(&out, 0, &what);
    assert_eq!(
        carried.command,
        WindowCommand::FocusWindow { window: w },
        "{what} must send focus-window naming its --window."
    );
    assert_eq!(
        carried.activation_token.as_deref(),
        Some(token.as_str()),
        "{what} must hand the listener the token it was started with, {token:?}; the listener \
         drained {:?}. None means wolf sent no activation_token, so the app has no token to raise \
         its window with.",
        carried.activation_token
    );

    let what = format!("wolf f.md with {ACTIVATION_TOKEN_ENV}={token}");
    let mut cmd = case.command(&["f.md"]);
    cmd.env(ACTIVATION_TOKEN_ENV, &token);
    let out = run_to_end(cmd, &what);
    assert_taken_exit(&out, &what);
    let taken = listener.drain_taken();
    let tokens: Vec<Option<&str>> = taken
        .iter()
        .map(|taken| taken.activation_token.as_deref())
        .collect();
    assert_eq!(
        tokens,
        vec![Some(token.as_str())],
        "{what} must queue one open request carrying the token it was started with, {token:?}; \
         the drain holds requests with the tokens {tokens:?}. [None] means the open request \
         carries no token though the command does; [] that nothing was queued."
    );

    let what = format!("wolf {args:?} with no {ACTIVATION_TOKEN_ENV}");
    let (carried, out) = carry_out_with(
        &listener,
        case.command(&args),
        &what,
        Carry::Done(Some(w), None),
    );
    assert_exit(&out, 0, &what);
    assert_eq!(
        carried.activation_token, None,
        "{what} must send no token; the listener drained {:?}, which the command was not given.",
        carried.activation_token
    );
}

/// TK2: an `XDG_ACTIVATION_TOKEN` set to the empty string is as if unset: the request line holds
/// no `activation_token` key, where a non-empty one puts the key there.
#[test]
fn an_empty_activation_token_is_not_sent() {
    let rows: [(&str, Option<&str>); 2] = [
        ("a non-empty token", Some("wolf-test-token")),
        ("an empty token", None),
    ];
    for (what, expected) in rows {
        let value = expected.unwrap_or_default();
        let what = format!("wolf f.md with {what}, {ACTIVATION_TOKEN_ENV}={value:?},");
        let case = new_case();
        let server = serve_object_once(case.raw(), vec![OpenReply::Taken]);
        let mut cmd = case.command(&["f.md"]);
        cmd.env(ACTIVATION_TOKEN_ENV, value);
        let out = run_to_end(cmd, &what);
        let object = served(server, &what);
        assert_taken_exit(&out, &what);
        let sent = object.get("activation_token");
        assert_eq!(
            sent.and_then(Value::as_str),
            expected,
            "{what} must send activation_token {expected:?}, None meaning no such key; it sent \
             {sent:?}, in the request {object}. Some(\"\") means an empty variable is passed on \
             as a token."
        );
        assert!(
            expected.is_some() || sent.is_none(),
            "{what} must send no activation_token key at all; it sent {sent:?} in {object}."
        );
    }
}

/// A stand-in for the app that records where its stdout and its stderr lead, one line each,
/// read through its own pid, since `/proc/self` inside `$(…)` names that substitution's pipe.
#[cfg(target_os = "linux")]
const FAKE_GNOME_STREAMS: &str = r#"#!/bin/sh
out=$(readlink "/proc/$$/fd/1")
err=$(readlink "/proc/$$/fd/2")
printf '%s\n%s\n' "$out" "$err" >> "$WOLF_TEST_LAUNCH_LOG"
"#;

/// Runs `wolf f.md` with nothing listening and [`FAKE_GNOME_STREAMS`] beside a copy of it, its
/// stdout and stderr given as `stdout` and `stderr`, finishing as
/// [`a_missing_listener_starts_the_wolf_gnome_beside_it`] does. Returns the targets the launched
/// stand-in read for its stdout and its stderr.
#[cfg(target_os = "linux")]
fn launched_streams(case: &Case, stdout: Stdio, stderr: Stdio, what: &str) -> (String, String) {
    let case_dir = case.work.parent().expect("a case's work dir has a parent");
    let wolf = copy_wolf(&env().bin, &case_dir.join("bin"));
    write_executable(
        &wolf.with_file_name("wolf-gnome"),
        FAKE_GNOME_STREAMS.as_bytes(),
    );
    let log = case_dir.join("launch.log");
    let mut cmd = Command::new(&wolf);
    cmd.arg("f.md")
        .current_dir(&case.work)
        .env("WOLF_STATE_DIR", STATE_FROM_WORK)
        .env_remove(SESSION_ENV)
        .env_remove(ACTIVATION_TOKEN_ENV)
        .env(LAUNCH_LOG_ENV, &log)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    let mut child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("failed to spawn {what}: {e}"));
    let deadline = Instant::now() + RUN_WAIT;
    while !log.exists() {
        if child.try_wait().expect("try_wait failed").is_some() {
            let out = wait_to_end(child, what);
            panic!(
                "{what} exited {:?} without starting the wolf-gnome beside it.",
                out.status
            );
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("{what} started no wolf-gnome within {RUN_WAIT:?}.");
        }
        thread::sleep(Duration::from_millis(20));
    }

    // The launched app listens where the command connects, as the real one would.
    let listener = case.listen();
    let out = wait_to_end(child, what);
    assert_taken_exit(&out, what);
    assert_eq!(
        listener.drain_requests().len(),
        1,
        "{what} must send its request to the listener bound after the launch."
    );

    let lines = {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            let lines: Vec<String> = text.lines().map(str::to_owned).collect();
            if (text.ends_with('\n') && !lines.is_empty()) || Instant::now() >= deadline {
                break lines;
            }
            thread::sleep(Duration::from_millis(20));
        }
    };
    let [out, err] = <[String; 2]>::try_from(lines).unwrap_or_else(|lines| {
        panic!(
            "the stand-in must have been started once, writing its stdout's and its stderr's \
             targets; it wrote {lines:?}. More means {what} started it again on a retry."
        )
    });
    (out, err)
}

/// LS1: the app the Linux `wolf` starts holds none of the command's pipes, so `$(wolf …)` ends
/// when the command does, and keeps a regular file the command writes to.
#[cfg(target_os = "linux")]
#[test]
fn the_launched_app_holds_no_pipe_or_terminal_of_the_command() {
    let what = "wolf f.md with its stdout and stderr piped and nothing listening";
    let case = new_case();
    let (out, err) = launched_streams(&case, Stdio::piped(), Stdio::piped(), what);
    assert_eq!(
        (out.as_str(), err.as_str()),
        ("/dev/null", "/dev/null"),
        "the app {what} starts must have its stdout and stderr on /dev/null; they lead to \
         ({out:?}, {err:?}), as (stdout, stderr). A pipe:[…] means the app holds the command's \
         pipe, so a script reading the command's output waits until the app quits."
    );

    let what = "wolf f.md with its stdout and stderr on two files and nothing listening";
    let case = new_case();
    let case_dir = case.work.parent().expect("a case's work dir has a parent");
    let create = |name: &str| {
        let path = case_dir.join(name);
        let file = std::fs::File::create(&path)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", path.display()));
        let canonical = std::fs::canonicalize(&path)
            .unwrap_or_else(|e| panic!("{} does not resolve: {e}", path.display()));
        (file, canonical.to_string_lossy().into_owned())
    };
    let (out_file, out_path) = create("stdout.txt");
    let (err_file, err_path) = create("stderr.txt");
    let (out, err) = launched_streams(&case, out_file.into(), err_file.into(), what);
    assert_eq!(
        (out.as_str(), err.as_str()),
        (out_path.as_str(), err_path.as_str()),
        "the app {what} starts must inherit both files, as (stdout, stderr); they lead to \
         ({out:?}, {err:?}). /dev/null means a file is nulled too, so the app's output is lost \
         where nothing waits on it."
    );
}

/// W8: JSON output holds after a usage error that precedes `-o json`, and a command's help in
/// JSON is that command's.
#[test]
fn json_output_holds_after_a_usage_error_and_for_a_command_help() {
    let u = TabId::random().to_string();
    let args = ["get-tab", "--tab", &u, "extra", "-o", "json"];
    let what = format!("wolf {args:?}");
    let out = run_unconnected(&args, None, &what);
    assert_json_failure(&out, "usage", &what);

    let args = ["get-tab", "-o", "json", "help"];
    let what = format!("wolf {args:?}");
    let out = run_unconnected(&args, None, &what);
    assert_exit(&out, 0, &format!("{what}, which asks for help,"));
    let object = json_object(&out, &what);
    assert_keys(&object, &["help"], &format!("{what}'s object"));
    let help = object["help"].as_str().unwrap_or_default();
    assert!(
        is_command_usage(help, "get-tab"),
        "{what} must print get-tab's help under `help`, starting `usage: wolf get-tab`; it \
         printed {help:?}."
    );
    assert_no_stderr(&out, &what);
}

/// SX8b. `new-session --dir` naming a file is a usage error, before `wolf` starts anything.
#[test]
fn new_session_refuses_a_dir_that_is_no_directory() {
    let file = env().bin.to_string_lossy().into_owned();
    let args = ["new-session", "--dir", file.as_str(), "-o", "json"];
    let what = format!("wolf {args:?}, whose --dir names a file,");
    let out = run_unconnected(&args, None, &what);
    assert_json_failure(&out, "usage", &what);
}

/// SX14b. `new-window --session` naming no session, running or saved, is `not-found` before
/// `wolf` connects to the application.
#[test]
fn new_window_with_no_such_session_is_not_found_before_connecting() {
    let id = SessionId::random().to_string();
    let args = ["new-window", "--session", id.as_str(), "-o", "json"];
    let what = format!("wolf {args:?}, a session no server runs and no row saves,");
    let out = run_unconnected(&args, None, &what);
    assert_json_failure(&out, "not-found", &what);
}

/// SX14c. `new-tab --dir` sends its directory made absolute against the working directory, and no
/// session.
#[test]
fn new_tab_carries_its_dir_as_an_absolute_path() {
    let case = new_case();
    let listener = case.listen();
    listener.take_window_commands();
    std::fs::create_dir(case.work.join("sub")).expect("failed to create sub");
    let args = ["new-tab", "--dir", "sub"];
    let (command, out) = carry_out(
        &case,
        &listener,
        &args,
        Carry::Done(Some(WindowId::random()), Some(TabId::random())),
    );
    assert_exit(&out, 0, &format!("wolf {args:?}"));
    assert_eq!(
        command,
        WindowCommand::NewTab {
            window: None,
            session: None,
            dir: Some(case.work.join("sub")),
            machine: None,
        },
        "wolf {args:?} run in {} must send new-tab with dir {}, absolute, and no session; a \
         relative dir means it was sent unresolved",
        case.work.display(),
        case.work.join("sub").display()
    );
}

/// SX14d. `new-tab --dir` naming a file is a usage error, before `wolf` connects.
#[test]
fn new_tab_refuses_a_dir_that_is_no_directory() {
    let file = env().bin.to_string_lossy().into_owned();
    let args = ["new-tab", "--dir", file.as_str(), "-o", "json"];
    let what = format!("wolf {args:?}, whose --dir names a file,");
    let out = run_unconnected(&args, None, &what);
    assert_json_failure(&out, "usage", &what);
}

/// SX26. `new-tab` prints the session the front-end answers it attached, beside the window and
/// tab.
#[test]
fn new_and_done_print_the_attached_session() {
    let case = new_case();
    let listener = case.listen();
    listener.take_window_commands();
    let (s, w, t) = (SessionId::random(), WindowId::random(), TabId::random());
    let args = ["new-tab", "-o", "json"];
    let (_, out) = carry_out(
        &case,
        &listener,
        &args,
        Carry::Attached(s, Some(w), Some(t)),
    );
    assert_json_success(
        &out,
        &json!({ "session": s.to_string(), "window": w.to_string(), "tab": t.to_string() }),
        &format!("wolf {args:?} answered done with session {s}"),
    );
}

impl Case {
    /// A real listener whose store holds one window with one core tab, which posted a tab of
    /// `directory`. The tab is served under `served` when given, and has the store mint it a
    /// session otherwise. Keep the temp dir alive while the listener answers.
    fn listen_one_tab(
        &self,
        directory: &str,
        served: Option<SessionId>,
    ) -> (OpenListener, WindowId, TabId, SessionId, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("failed to create the store's temp dir");
        let store = AppStateStore::open(dir.path());
        let (window, tab) = (WindowId::random(), TabId::random());
        store.submit(
            vec![WindowEntry {
                id: window,
                frame: Frame {
                    x: None,
                    y: None,
                    width: 800.0,
                    height: 600.0,
                },
                active_tab: 0,
                minimized: false,
                tabs: vec![TabEntry::Core(tab)],
            }],
            vec![vec![0]],
        );
        store.set_tab(
            tab,
            Tab {
                id: tab,
                directory: directory.to_owned(),
                content: TabContent::default(),
            },
        );
        let session = match served {
            Some(session) => {
                store.serve_tab(tab, session);
                session
            }
            None => store.session_of(tab),
        };
        let listener = self.listen();
        listener.answer_windows_from(store);
        (listener, window, tab, session, dir)
    }
}

/// SX16a and SX16c. `get-tab` of a folder tab served under a session reports that session.
#[test]
fn get_tab_reports_a_folder_tabs_session() {
    let case = new_case();
    let folder = case.work.to_string_lossy().into_owned();
    let served = SessionId::random();
    let (_listener, w, t, _, _dir) = case.listen_one_tab(&folder, Some(served));
    let ts = t.to_string();
    let out = case.run(&["get-tab", "-t", &ts, "-o", "json"], None);
    assert_json_success(
        &out,
        &json!({
            "id": ts,
            "session": served.to_string(),
            "window": w.to_string(),
            "active": true,
        }),
        &format!("wolf get-tab of a tab of {folder} served under {served}"),
    );
}

/// SX16b. `get-tab` of an empty tab reports no session, though the store minted it one.
#[test]
fn get_tab_reports_no_session_for_an_empty_tab() {
    let case = new_case();
    let (_listener, w, t, minted, _dir) = case.listen_one_tab("", None);
    let ts = t.to_string();
    let out = case.run(&["get-tab", "-t", &ts, "-o", "json"], None);
    assert_json_success(
        &out,
        &json!({ "id": ts, "session": null, "window": w.to_string(), "active": true }),
        &format!("wolf get-tab of an empty tab, for which the store minted session {minted}"),
    );
}

//! Headless tests of the `wolf-ffi` open-request surface macOS drives, over real Unix-domain
//! sockets and `wolf-core`'s real `OpenClient`: `wolf_ffi_open_listen` and `wolf_ffi_open_stop`,
//! the drained `FfiOpenItem`s with each request resolved as `specs/cli-and-file-open.md` §1 and
//! §3 say, the wake `wolf_ffi_set_open_wake` registers, and `wolf_ffi_open_item`, Finder's route.
//! A window command the listener takes drains as an item naming its command and IDs, which
//! answers the command. Each item names the machine `--host` gave its request or command.
//!
//! ## Relative socket paths
//!
//! No absolute socket path under Bazel's test `TMPDIR` fits 103 bytes inside the macOS gate, so
//! the binary enters a kept, canonical temp dir once ([`base`]), as
//! `crates/wolf-core/tests/open_channel.rs` does, and every state dir is named relative to it.
//!
//! ## One listener per process
//!
//! The listener and the wake are process-wide, so every test takes [`SERIAL`] for its whole
//! body. The discriminants are local constants mirroring the bridge's private `open_kind` and
//! `window_command`.
//!
//! ## Premises about the components
//!
//! - The listener queues a plain request before it replies `Taken`, and a wait just after it, so
//!   every drain here polls until the requests it expects arrive.
//! - `wolf_core::SessionId` parses either case and displays lowercase, so a request sent with an
//!   uppercase ID drains lowercase only if the bridge formats the parsed ID.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use wolf_core::{
    open_socket_path, ErrorCode, OpenChannelError, OpenClient, OpenReply, OpenRequest, SessionId,
    TabId, WindowCommand, WindowId,
};
use wolf_ffi::{
    wolf_ffi_open_drain, wolf_ffi_open_item, wolf_ffi_open_listen, wolf_ffi_open_stop,
    wolf_ffi_set_open_wake, FfiOpenItem,
};

// `open_kind`
const ACTIVATE: u8 = 0;
const DIRECTORY: u8 = 1;
const FILE: u8 = 2;
// `window_command`
const OPEN: u8 = 0;
const NEW_TAB: u8 = 2;
const FOCUS_TAB: u8 = 6;

/// How long a test waits for a reply, a drain or a wake before failing rather than hanging.
const WAIT: Duration = Duration::from_secs(10);

/// How often a wait polls.
const POLL: Duration = Duration::from_millis(20);

/// Held for each test's whole body: the listener and the wake are process-wide.
static SERIAL: Mutex<()> = Mutex::new(());

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// The calls the registered open wake has had.
static WAKES: AtomicUsize = AtomicUsize::new(0);

extern "C" fn count_wake(_token: u64) {
    WAKES.fetch_add(1, Ordering::SeqCst);
}

/// Takes [`SERIAL`], surviving a test that panicked while holding it.
fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The canonical temp dir the binary runs in, made and entered once.
fn base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let kept = tempfile::Builder::new()
            .prefix("wolf-ffi-open")
            .tempdir()
            .expect("failed to create the base temp dir")
            .keep();
        let dir = std::fs::canonicalize(&kept).expect("failed to canonicalize the base dir");
        std::env::set_current_dir(&dir).expect("failed to enter the base dir");
        dir
    })
}

/// A fresh relative name under [`base`] that does not exist yet.
fn fresh(prefix: &str) -> PathBuf {
    base();
    PathBuf::from(format!(
        "{prefix}{}",
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Binds the process-wide listener in a fresh state dir and returns that dir.
fn listen() -> PathBuf {
    let state = fresh("s");
    let answer = wolf_ffi_open_listen(state.display().to_string());
    assert_eq!(
        answer,
        "",
        "wolf_ffi_open_listen({}) must answer \"\" for a bindable state dir; it answered an error",
        state.display()
    );
    state
}

/// A fresh project under [`base`]: `<project>/sub/` and the file `<project>/notes.md`, absolute.
fn project() -> PathBuf {
    let dir = base().join(fresh("p"));
    std::fs::create_dir_all(dir.join("sub")).expect("failed to create the project");
    std::fs::write(dir.join("notes.md"), "# notes\n").expect("failed to write notes.md");
    dir
}

/// Sends `request` through a real `OpenClient` and waits for `Taken`.
fn send(state: &Path, request: &OpenRequest) {
    let mut client = OpenClient::connect(state)
        .unwrap_or_else(|e| panic!("OpenClient::connect({}) failed: {e:?}", state.display()));
    client
        .set_read_timeout(Some(WAIT))
        .expect("set_read_timeout failed");
    client.send(request).expect("send failed");
    let reply = client.read_reply().expect("read_reply failed");
    assert_eq!(
        reply,
        Some(OpenReply::Taken),
        "the listener must take {request:?}; a refusal means the request is malformed"
    );
}

/// Sends `line` raw, as a client with another serializer might, and waits for `Taken`.
fn send_raw(state: &Path, line: &str) {
    let socket = open_socket_path(state).expect("the state dir's socket path must fit");
    let mut stream = UnixStream::connect(&socket)
        .unwrap_or_else(|e| panic!("connect({}) failed: {e}", socket.display()));
    stream
        .set_read_timeout(Some(WAIT))
        .expect("set_read_timeout failed");
    stream
        .write_all(format!("{line}\n").as_bytes())
        .expect("write failed");
    let mut reply = String::new();
    BufReader::new(stream)
        .read_line(&mut reply)
        .expect("read_line failed");
    assert!(
        reply.contains("\"taken\""),
        "the listener must take the raw request {line}; it replied {reply:?}"
    );
}

/// One drained item, read through its accessors.
#[derive(Debug, PartialEq, Eq)]
struct Drained {
    kind: u8,
    path: String,
    session_id: String,
}

/// Drains until `count` items have arrived or [`WAIT`] passes, and returns the items themselves.
fn drain_items(count: usize) -> Vec<FfiOpenItem> {
    let deadline = Instant::now() + WAIT;
    let mut items = Vec::new();
    loop {
        items.extend(wolf_ffi_open_drain());
        if items.len() >= count || Instant::now() >= deadline {
            return items;
        }
        std::thread::sleep(POLL);
    }
}

/// Drains until `count` items have arrived or [`WAIT`] passes, and returns what arrived.
fn drain(count: usize) -> Vec<Drained> {
    let deadline = Instant::now() + WAIT;
    let mut items = Vec::new();
    loop {
        for item in wolf_ffi_open_drain() {
            items.push(Drained {
                kind: item.kind(),
                path: item.path(),
                session_id: item.session_id(),
            });
        }
        if items.len() >= count || Instant::now() >= deadline {
            return items;
        }
        std::thread::sleep(POLL);
    }
}

fn request(path: Option<PathBuf>, session_id: Option<SessionId>) -> OpenRequest {
    OpenRequest {
        path,
        wait: false,
        session_id,
        ..OpenRequest::default()
    }
}

/// R1: a file request whose path has a `..` segment drains as `FILE`, resolved.
#[test]
fn a_file_request_drains_resolved() {
    let _serial = serial();
    let state = listen();
    let dir = project();
    let through_dotdot = dir.join("sub").join("..").join("notes.md");
    let missing = dir.join("sub").join("..").join("sub").join("later.md");

    send(&state, &request(Some(through_dotdot.clone()), None));
    send(&state, &request(Some(missing.clone()), None));
    let items = drain(2);
    wolf_ffi_open_stop();

    assert_eq!(
        items,
        [
            Drained {
                kind: FILE,
                path: dir.join("notes.md").display().to_string(),
                session_id: String::new(),
            },
            Drained {
                kind: FILE,
                path: dir.join("sub").join("later.md").display().to_string(),
                session_id: String::new(),
            },
        ],
        "{} and the missing {} must drain in order as FILE items on their resolved paths, with \
         no session ID. A path with `..` in it means the drain answers the request's raw path, not \
         OpenRequest::target()'s; DIRECTORY means the kind is mis-mapped; one item or none means \
         a request was lost.",
        through_dotdot.display(),
        missing.display()
    );
}

/// R2: a directory request drains as `DIRECTORY` with its canonical path, and a request with no
/// path as `ACTIVATE`.
#[test]
fn a_directory_and_an_activate_request_drain_by_kind() {
    let _serial = serial();
    let state = listen();
    let dir = project();
    let through_dotdot = dir.join("sub").join("..");

    send(&state, &request(Some(through_dotdot.clone()), None));
    send(&state, &request(None, None));
    let items = drain(2);
    wolf_ffi_open_stop();

    assert_eq!(
        items,
        [
            Drained {
                kind: DIRECTORY,
                path: dir.display().to_string(),
                session_id: String::new(),
            },
            Drained {
                kind: ACTIVATE,
                path: String::new(),
                session_id: String::new(),
            },
        ],
        "{} must drain as DIRECTORY on its canonical path {}, then the request with no path as \
         ACTIVATE with path \"\". FILE for the first means the kind treats a directory as a \
         file, so Open Folder never runs; a raw path means the drain skips the resolution.",
        through_dotdot.display(),
        dir.display()
    );
}

/// SX17d: a request's session ID drains with it, lowercase, and a request with none drains `""`.
#[test]
fn an_open_items_session_id_is_its_requests() {
    let _serial = serial();
    let state = listen();
    let dir = project();
    let file = dir.join("notes.md");
    let sent = SessionId::random();
    let upper = "0A1B2C3D-4E5F-4A6B-8C7D-8E9FA0B1C2D3";

    send(&state, &request(Some(file.clone()), Some(sent)));
    send_raw(
        &state,
        &format!(
            "{{\"command\":\"open-file\",\"path\":\"{}\",\"session_id\":\"{upper}\"}}",
            file.display()
        ),
    );
    send(&state, &request(Some(file.clone()), None));
    let items = drain(3);
    wolf_ffi_open_stop();

    let ids: Vec<&str> = items.iter().map(|item| item.session_id.as_str()).collect();
    assert_eq!(
        ids,
        [sent.to_string().as_str(), upper.to_lowercase().as_str(), ""],
        "the three requests must drain with the session IDs they carried, in order: {sent}, the \
         uppercase {upper} as lowercase, and \"\" for none. \"\" for the first two means \
         FfiOpenItem::session_id drops the ID, so WOLF_SESSION_ID never routes the file; the \
         uppercase form means the bridge passes the raw text rather than the parsed ID."
    );
}

/// R4: the callback `wolf_ffi_set_open_wake` registers runs once per taken request.
#[test]
fn the_open_wake_runs_once_per_taken_request() {
    let _serial = serial();
    wolf_ffi_set_open_wake(Some(count_wake));
    let state = listen();
    let file = project().join("notes.md");
    let before = WAKES.load(Ordering::SeqCst);

    for _ in 0..3 {
        send(&state, &request(Some(file.clone()), None));
    }
    let items = drain(3);
    let deadline = Instant::now() + WAIT;
    while WAKES.load(Ordering::SeqCst) - before < 3 && Instant::now() < deadline {
        std::thread::sleep(POLL);
    }
    let woken = WAKES.load(Ordering::SeqCst) - before;
    wolf_ffi_open_stop();
    wolf_ffi_set_open_wake(None);

    assert_eq!(
        items.len(),
        3,
        "premise: three requests sent must drain as three items; drained {items:?}"
    );
    assert_eq!(
        woken, 3,
        "the registered open wake must run once per taken request, 3 here; 0 means the \
         listener's WakeFn never reaches the registered callback, so the app drains only by \
         chance; more than 3 means a request wakes twice."
    );
}

/// R5: `wolf_ffi_open_stop` removes the socket, so a connect finds nothing listening and a drain
/// is empty.
#[test]
fn stopping_removes_the_socket() {
    let _serial = serial();
    let state = listen();
    let socket = open_socket_path(&state).expect("the state dir's socket path must fit");
    assert!(
        socket.exists(),
        "premise: a bound listener must have its socket file at {}",
        socket.display()
    );

    wolf_ffi_open_stop();
    assert!(
        !socket.exists(),
        "after wolf_ffi_open_stop the socket file {} must be gone; it remains, so the listener \
         was not dropped",
        socket.display()
    );
    match OpenClient::connect(&state) {
        Err(OpenChannelError::NotListening(_)) => {}
        Ok(_) => {
            panic!("after wolf_ffi_open_stop a connect must find nothing listening; it connected")
        }
        Err(e) => panic!("after wolf_ffi_open_stop a connect must fail NotListening, not {e:?}"),
    }
    assert!(
        wolf_ffi_open_drain().is_empty(),
        "with no listener, wolf_ffi_open_drain must answer no items"
    );
}

/// R6: a state dir whose socket path is over 103 bytes makes `wolf_ffi_open_listen` answer an
/// error message.
#[test]
fn an_over_long_socket_path_answers_an_error() {
    let _serial = serial();
    base();
    let mut name = format!("long{}-", COUNTER.fetch_add(1, Ordering::Relaxed));
    while name.len() < 100 {
        name.push('x');
    }
    let answer = wolf_ffi_open_listen(name.clone());
    wolf_ffi_open_stop();

    assert!(
        open_socket_path(Path::new(&name)).is_err(),
        "premise: {name}'s socket path must be over the limit"
    );
    assert_ne!(
        answer, "",
        "wolf_ffi_open_listen({name}) must answer the bind's error, since its socket path is over \
         103 bytes; \"\" means the error was swallowed and the app would run without listening"
    );
}

/// R7: `wolf_ffi_open_item` resolves a path as a request with no session ID does, and `""` is
/// `ACTIVATE`.
#[test]
fn an_open_item_resolves_as_a_request_without_a_session_id() {
    let _serial = serial();
    let dir = project();
    let cases = [
        (
            dir.join("sub").join("..").join("notes.md"),
            FILE,
            dir.join("notes.md").display().to_string(),
        ),
        (
            dir.join("sub").join(".."),
            DIRECTORY,
            dir.display().to_string(),
        ),
        (PathBuf::new(), ACTIVATE, String::new()),
    ];
    for (given, kind, path) in cases {
        let item = wolf_ffi_open_item(given.display().to_string());
        assert_eq!(
            Drained {
                kind: item.kind(),
                path: item.path(),
                session_id: item.session_id(),
            },
            Drained {
                kind,
                path: path.clone(),
                session_id: String::new(),
            },
            "wolf_ffi_open_item({:?}) must be kind {kind} on {path:?} with no session ID, as a \
             request with no WOLF_SESSION_ID resolves. The given path back means Finder's route \
             skips the resolution; a wrong kind means it decides directory and file apart from \
             OpenRequest::target().",
            given.display()
        );
    }
}

/// F1: a wait drains as an item holding its wait, and a plain request as one holding none.
#[test]
fn a_wait_drains_holding_its_wait() {
    let _serial = serial();
    let state = listen();
    let file = project().join("notes.md");

    let mut client = OpenClient::connect(&state)
        .unwrap_or_else(|e| panic!("OpenClient::connect({}) failed: {e:?}", state.display()));
    client
        .set_read_timeout(Some(WAIT))
        .expect("set_read_timeout failed");
    client
        .send(&OpenRequest {
            path: Some(file.clone()),
            wait: true,
            session_id: None,
            ..OpenRequest::default()
        })
        .expect("send failed");
    assert_eq!(
        client.read_reply().expect("read_reply failed"),
        Some(OpenReply::Taken),
        "premise: the listener must take a wait for a file"
    );
    let waited = drain_items(1);
    send(&state, &request(Some(file.clone()), None));
    let plain = drain_items(1);
    wolf_ffi_open_stop();

    assert_eq!(
        (waited.len(), plain.len()),
        (1, 1),
        "premise: the wait and the plain request must each drain as one item"
    );
    assert!(
        waited[0].waits(),
        "the wait for {} must drain as an item that holds its wait; false means the bridge \
         dropped the OpenWait, so the command is answered 1 before the file even opens",
        file.display()
    );
    assert!(
        !plain[0].waits(),
        "a plain request must drain as an item holding no wait; true means waits() does not \
         read the item's wait, so a plain request would be handed to wait_on"
    );
    drop(waited);
    drop(client);
}

/// Connects to `state`, sends `command` through `OpenClient::send_command`, and returns the
/// client once it has read `Taken`, for the command's answer.
fn send_command(state: &Path, command: &WindowCommand) -> OpenClient {
    let mut client = OpenClient::connect(state)
        .unwrap_or_else(|e| panic!("OpenClient::connect({}) failed: {e:?}", state.display()));
    client
        .set_read_timeout(Some(WAIT))
        .expect("set_read_timeout failed");
    client.send_command(command).expect("send_command failed");
    assert_eq!(
        client.read_reply().expect("read_reply failed"),
        Some(OpenReply::Taken),
        "the listener wolf_ffi_open_listen binds must take {command:?}; an Error with code \
         NotImplemented means it does not take window commands"
    );
    client
}

/// The command's answer, read after the item answered it.
fn answer_of(client: &mut OpenClient) -> Option<OpenReply> {
    client.read_reply().unwrap_or_else(|e| {
        panic!("reading the command's answer failed, such as by timing out: {e:?}")
    })
}

/// F1: a window command drains as an item naming its command and its IDs, and the item's
/// `answer` reaches the command as `Done`.
#[test]
fn a_window_command_drains_with_its_ids_and_is_answered() {
    let _serial = serial();
    let state = listen();
    let (window, tab) = (WindowId::random(), TabId::random());
    let mut client = send_command(
        &state,
        &WindowCommand::NewTab {
            window: Some(window),
            session: None,
            dir: None,
            machine: None,
        },
    );

    let items = drain_items(1);
    assert_eq!(
        items.len(),
        1,
        "premise: the new-tab command must drain as one item"
    );
    let item = &items[0];
    assert_eq!(
        (
            item.command(),
            item.command_window(),
            item.command_tab(),
            item.kind()
        ),
        (NEW_TAB, window.to_string(), String::new(), ACTIVATE),
        "new-tab with window {window} must drain as command NEW_TAB {NEW_TAB} naming that \
         window, with no tab and the ACTIVATE kind, as (command, window, tab, kind)"
    );
    item.answer(window.to_string(), tab.to_string(), String::new());
    let done = answer_of(&mut client);
    wolf_ffi_open_stop();
    assert_eq!(
        done,
        Some(OpenReply::Done {
            session: None,
            window: Some(window),
            tab: Some(tab),
        }),
        "answer({window}, {tab}, \"\") must reach the command as Done with no session, that window \
         and that tab"
    );
}

/// F2: `focus-tab` drains with its tab and whether to focus its window.
#[test]
fn focus_tab_drains_with_its_tab_and_focus_window() {
    let _serial = serial();
    let state = listen();
    let tab = TabId::random();
    let client = send_command(
        &state,
        &WindowCommand::FocusTab {
            tab,
            focus_window: false,
        },
    );
    let items = drain_items(1);
    wolf_ffi_open_stop();
    assert_eq!(
        items.len(),
        1,
        "premise: the focus-tab command must drain as one item"
    );
    assert_eq!(
        (
            items[0].command(),
            items[0].command_tab(),
            items[0].focus_window()
        ),
        (FOCUS_TAB, tab.to_string(), false),
        "focus-tab {tab} with focus_window false must drain as command FOCUS_TAB {FOCUS_TAB} on \
         that tab with focus_window() false; true means the item ignores the request's flag, so \
         --no-focus-window raises the window anyway"
    );
    drop(items);
    drop(client);
}

/// F3: an open request drains as no command, and as one that focuses its window.
#[test]
fn an_open_request_drains_as_no_command() {
    let _serial = serial();
    let state = listen();
    send(&state, &request(Some(project().join("notes.md")), None));
    let items = drain_items(1);
    wolf_ffi_open_stop();
    assert_eq!(
        items.len(),
        1,
        "premise: the open request must drain as one item"
    );
    assert_eq!(
        (items[0].command(), items[0].focus_window()),
        (OPEN, true),
        "an open request must drain as command OPEN {OPEN} with focus_window() true; another \
         command means the coordinator would carry it out as a window command"
    );
}

/// F4: a command item answers the command `refused` or `not-found`, with the message it is
/// given.
#[test]
fn a_command_item_answers_refused_and_not_found() {
    let _serial = serial();
    let state = listen();
    let mut refused = send_command(
        &state,
        &WindowCommand::CloseWindow {
            window: WindowId::random(),
        },
    );
    let items = drain_items(1);
    let mut missing = send_command(
        &state,
        &WindowCommand::CloseTab {
            tab: TabId::random(),
        },
    );
    let more = drain_items(1);
    assert_eq!(
        (items.len(), more.len()),
        (1, 1),
        "premise: each close command must drain as one item"
    );
    items[0].answer_refused("r".to_owned());
    more[0].answer_not_found("n".to_owned());
    let (refused, missing) = (answer_of(&mut refused), answer_of(&mut missing));
    wolf_ffi_open_stop();
    assert_eq!(
        refused,
        Some(OpenReply::Error {
            code: ErrorCode::Refused,
            message: "r".to_owned(),
        }),
        "answer_refused(\"r\") must reach the command as Error with code Refused and message r"
    );
    assert_eq!(
        missing,
        Some(OpenReply::Error {
            code: ErrorCode::NotFound,
            message: "n".to_owned(),
        }),
        "answer_not_found(\"n\") must reach the command as Error with code NotFound and message n"
    );
}

/// SX17a: a `new-tab` naming a session drains as an item whose `command_session` is that
/// session, lowercase, and whose `command_dir` is `""`; one naming a directory the reverse.
#[test]
fn a_window_command_item_exposes_its_session_and_dir() {
    let _serial = serial();
    let state = listen();
    let upper = "0A1B2C3D-4E5F-4A6B-8C7D-8E9FA0B1C2D3";
    send_raw(
        &state,
        &format!("{{\"command\":\"new-tab\",\"session\":\"{upper}\"}}"),
    );
    let by_session = drain_items(1);
    let dir = project();
    let by_dir_client = send_command(
        &state,
        &WindowCommand::NewTab {
            window: None,
            session: None,
            dir: Some(dir.clone()),
            machine: None,
        },
    );
    let by_dir = drain_items(1);
    wolf_ffi_open_stop();
    assert_eq!(
        (by_session.len(), by_dir.len()),
        (1, 1),
        "premise: each new-tab command must drain as one item"
    );
    let read = |item: &FfiOpenItem| (item.command(), item.command_session(), item.command_dir());
    assert_eq!(
        (read(&by_session[0]), read(&by_dir[0])),
        (
            (NEW_TAB, upper.to_lowercase(), String::new()),
            (NEW_TAB, String::new(), dir.display().to_string()),
        ),
        "a new-tab naming session {upper} must drain with that session lowercase and no dir, and \
         one naming {} with that dir and no session, each as (command, command_session, \
         command_dir); \"\" where a value is due means the item drops it, so the front-end opens \
         an empty tab",
        dir.display()
    );
    drop(by_dir_client);
}

/// SX17c: a command item's `answer` reaches the command as `Done` naming the session it is given.
#[test]
fn answer_carries_the_session() {
    let _serial = serial();
    let state = listen();
    let (session, window, tab) = (SessionId::random(), WindowId::random(), TabId::random());
    let mut client = send_command(
        &state,
        &WindowCommand::NewWindow {
            session: Some(session),
            dir: None,
            machine: None,
        },
    );
    let items = drain_items(1);
    assert_eq!(
        items.len(),
        1,
        "premise: the new-window command must drain as one item"
    );
    items[0].answer(window.to_string(), tab.to_string(), session.to_string());
    let done = answer_of(&mut client);
    wolf_ffi_open_stop();
    assert_eq!(
        done,
        Some(OpenReply::Done {
            session: Some(session),
            window: Some(window),
            tab: Some(tab),
        }),
        "answer({window}, {tab}, {session}) must reach the command as Done naming that session, \
         window and tab; session None means the answer drops the session"
    );
}

/// FH1: an item names the machine `--host` gave its request or command, `""` for none, and an
/// open request of another machine keeps its path as sent with the kind the request says.
#[test]
fn an_item_names_its_machine() {
    let _serial = serial();
    let state = listen();
    let path = "/wolf-fh-nowhere/d";
    let dir = PathBuf::from("/wolf-fh-nowhere/p");
    let open_line = |directory: bool| {
        format!(
            "{{\"command\":\"open-file\",\"path\":\"{path}\",\"machine\":\"m\",\
             \"directory\":{directory}}}"
        )
    };
    send_raw(&state, &open_line(true));
    let as_directory = drain_items(1);
    send_raw(&state, &open_line(false));
    let as_file = drain_items(1);
    let command_client = send_command(
        &state,
        &WindowCommand::NewTab {
            window: None,
            session: None,
            dir: Some(dir.clone()),
            machine: Some("m".to_owned()),
        },
    );
    let command = drain_items(1);
    send(&state, &request(Some(project().join("notes.md")), None));
    let local = drain_items(1);
    wolf_ffi_open_stop();
    assert_eq!(
        (
            as_directory.len(),
            as_file.len(),
            command.len(),
            local.len()
        ),
        (1, 1, 1, 1),
        "premise: each request and the command must drain as one item, as (directory, file, \
         new-tab, local)"
    );

    let read = |item: &FfiOpenItem| (item.kind(), item.path(), item.machine(), item.session_id());
    assert_eq!(
        (read(&as_directory[0]), read(&as_file[0])),
        (
            (DIRECTORY, path.to_owned(), "m".to_owned(), String::new()),
            (FILE, path.to_owned(), "m".to_owned(), String::new()),
        ),
        "open requests of {path} on machine m with directory true, then false, must drain as \
         DIRECTORY {DIRECTORY} then FILE {FILE}, each with that path, machine m and no session, \
         as (kind, path, machine, session_id); machine \"\" means the item drops the request's \
         machine, so the front-end would open the path on this machine"
    );
    assert_eq!(
        (
            command[0].command(),
            command[0].machine(),
            command[0].command_dir()
        ),
        (NEW_TAB, "m".to_owned(), dir.display().to_string()),
        "a new-tab naming machine m and {} must drain as NEW_TAB {NEW_TAB} with machine m and \
         that dir, as (command, machine, command_dir); machine \"\" means the item drops the \
         command's machine",
        dir.display()
    );
    assert_eq!(
        local[0].machine(),
        "",
        "an open request naming no machine must drain with machine \"\", this machine"
    );
    drop(command);
    drop(command_client);
}

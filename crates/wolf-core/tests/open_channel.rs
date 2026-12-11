//! Headless tests of the open channel of `specs/cli-and-file-open.md` §2 over real Unix-domain
//! sockets: `open_socket_path` and its 103-byte limit, `OpenListener` answering a request by its
//! command, taking, refusing and queueing requests and waking the front-end, a wait's `OpenWait`
//! and the replies it ends with, the activation token a request carries, a request or command
//! naming another machine, its socket's lifecycle, the line `OpenClient` sends, and its connect
//! and connect-or-launch.
//!
//! The window queries are answered from an attached `AppStateStore` to which the tests submit
//! windows of core tabs and post no tab, so only the submitted windows can answer. The window
//! commands are queued with the open requests, in arrival order, only once the listener takes
//! them, and each is answered by the front-end's `done` or `fail`, or by its drop.
//!
//! A wait and a command are answered `Taken` before they are queued, so a test drains either by
//! polling.
//!
//! ## Relative socket paths
//!
//! Bazel's test `TMPDIR` is about 120 bytes inside the macOS gate, so no absolute socket path
//! under it fits 103 bytes. The binary therefore changes into a kept, canonical temp dir once,
//! before any test touches a socket ([`base`]), and every test names its state dir relative to
//! it. The listener and the client measure a path as given, so a relative one is allowed.
//!
//! ## Premises about the components
//!
//! - Rust's runtime ignores `SIGPIPE`, so a write the listener stops reading fails with `EPIPE`
//!   rather than killing the binary, as `sigpipe.rs` states.
//! - A path of 103 bytes binds and connects on both platforms: macOS's `sun_path` holds 104
//!   bytes with the terminating NUL. [`socket_paths_over_103_bytes_are_refused`] measures it.
//! - A socket file outlives the `std` listener that bound it, which is what a crashed app leaves
//!   behind; [`a_stale_socket_is_replaced`] asserts it.
//! - A stream connect to a live datagram socket fails with `EPROTOTYPE`, not `ECONNREFUSED`, on
//!   both platforms; [`a_socket_of_another_kind_is_left_alone`] asserts it.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use wolf_core::app_state::{Frame, OpenTab, OpenWindow, TabEntry, WindowEntry};
use wolf_core::{
    open_socket_path, AppStateStore, ErrorCode, OpenChannelError, OpenClient, OpenListener,
    OpenReply, OpenRequest, OpenTarget, Queued, SessionId, TabId, TabRow, TakenRequest, WakeFn,
    WindowCommand, WindowId, WindowQuery, WindowRow, OPEN_SOCKET_NAME,
};

/// How long a test waits for a reply before failing rather than hanging.
const REPLY_WAIT: Duration = Duration::from_secs(10);

/// The timeout `connect_or_launch` gets where it must not run out.
const LAUNCH_WAIT: Duration = Duration::from_secs(5);

/// How long the launched "app" takes to bind, so the client must retry.
const LAUNCH_DELAY: Duration = Duration::from_millis(200);

/// The bytes a 103-byte socket path leaves for its state dir: the separator and
/// [`OPEN_SOCKET_NAME`] take the rest.
const DIR_AT_LIMIT: usize = 103 - 1 - OPEN_SOCKET_NAME.len();

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// The canonical temp dir the binary runs in, made and entered once. Every test calls it, through
/// [`fresh_state`] or [`dir_of_len`], before it names a relative path.
fn base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let kept = tempfile::Builder::new()
            .prefix("wolf-open")
            .tempdir()
            .expect("failed to create the base temp dir")
            .keep();
        let dir = std::fs::canonicalize(&kept).expect("failed to canonicalize the base dir");
        std::env::set_current_dir(&dir).expect("failed to enter the base dir");
        dir
    })
}

/// A fresh state dir, relative to [`base`], that does not exist yet.
fn fresh_state() -> PathBuf {
    base();
    PathBuf::from(format!("s{}", COUNTER.fetch_add(1, Ordering::Relaxed)))
}

/// A fresh relative state dir whose name is `len` bytes, that does not exist yet.
fn dir_of_len(len: usize) -> PathBuf {
    base();
    let mut name = format!("long{}-", COUNTER.fetch_add(1, Ordering::Relaxed));
    while name.len() < len {
        name.push('x');
    }
    assert_eq!(name.len(), len);
    PathBuf::from(name)
}

/// A wake that counts its calls.
fn counting_wake() -> (WakeFn, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&count);
    let wake: WakeFn = Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    (wake, count)
}

fn noop_wake() -> WakeFn {
    Arc::new(|| {})
}

fn bind(state: &Path) -> OpenListener {
    OpenListener::bind(state, noop_wake())
        .unwrap_or_else(|e| panic!("OpenListener::bind({}) failed: {e:?}", state.display()))
}

fn request(path: &str) -> OpenRequest {
    OpenRequest {
        path: Some(PathBuf::from(path)),
        wait: false,
        session_id: Some(SessionId::random()),
        ..OpenRequest::default()
    }
}

/// The error of `result`, failing with `what` when it is `Ok`.
fn err_of<T>(result: Result<T, OpenChannelError>, what: &str) -> OpenChannelError {
    match result {
        Ok(_) => panic!("{what} succeeded where it must fail"),
        Err(e) => e,
    }
}

/// Connects a client to `state`, sends `req`, and returns its first reply.
fn round_trip(state: &Path, req: &OpenRequest) -> OpenReply {
    let mut client = OpenClient::connect(state)
        .unwrap_or_else(|e| panic!("OpenClient::connect({}) failed: {e:?}", state.display()));
    client
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    client.send(req).expect("send failed");
    client
        .read_reply()
        .expect("read_reply failed, such as by timing out with no reply")
        .expect("the listener closed the connection without a reply")
}

/// Writes `line` as raw bytes to the socket at `socket` and returns the reply line, parsed.
fn raw_round_trip(socket: &Path, line: &str) -> OpenReply {
    let mut stream = UnixStream::connect(socket)
        .unwrap_or_else(|e| panic!("failed to connect to {}: {e}", socket.display()));
    stream
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    stream
        .write_all(line.as_bytes())
        .expect("failed to write the raw request");
    read_reply_line(stream)
}

fn read_reply_line(stream: UnixStream) -> OpenReply {
    let mut reply = String::new();
    BufReader::new(stream)
        .read_line(&mut reply)
        .expect("reading the reply failed, such as by timing out with no reply");
    serde_json::from_str(&reply)
        .unwrap_or_else(|e| panic!("the reply {reply:?} is not one JSON OpenReply line: {e}"))
}

fn assert_taken(reply: &OpenReply, what: &str) {
    assert!(
        matches!(reply, OpenReply::Taken),
        "{what} must be answered Taken; got {reply:?}."
    );
}

fn assert_refused(reply: &OpenReply, what: &str) {
    assert!(
        matches!(
            reply,
            OpenReply::Error { code: ErrorCode::BadRequest, message } if !message.is_empty()
        ),
        "{what} must be answered Error with code BadRequest and a message; got {reply:?}. \
         Another code means the listener misnames why it refused."
    );
}

#[test]
fn socket_paths_over_103_bytes_are_refused() {
    let at_limit = dir_of_len(DIR_AT_LIMIT);
    let path = open_socket_path(&at_limit)
        .unwrap_or_else(|e| panic!("a 103-byte socket path must be allowed: {e:?}"));
    assert_eq!(path, at_limit.join(OPEN_SOCKET_NAME));
    assert_eq!(path.as_os_str().len(), 103);

    // The premise: the kernel binds and connects a 103-byte path.
    let listener = bind(&at_limit);
    assert_taken(
        &round_trip(&at_limit, &request("/abs/limit.md")),
        "a request over a 103-byte socket path",
    );
    drop(listener);

    let over = dir_of_len(DIR_AT_LIMIT + 1);
    let err = err_of(
        open_socket_path(&over),
        "open_socket_path of a 104-byte path",
    );
    assert!(
        matches!(&err, OpenChannelError::PathTooLong { path, len: 104 } if *path == over.join(OPEN_SOCKET_NAME)),
        "a 104-byte socket path must be PathTooLong naming that path and length 104; got {err:?}. \
         Ok would mean the limit is 104, which leaves no byte for sun_path's NUL on macOS."
    );
    assert!(
        err.to_string().contains("103"),
        "the PathTooLong message must name the 103-byte limit; it reads {err}."
    );
}

#[test]
fn the_listener_refuses_an_over_long_path() {
    let over = dir_of_len(DIR_AT_LIMIT + 1);
    let err = err_of(
        OpenListener::bind(&over, noop_wake()),
        "binding a 104-byte path",
    );
    assert!(
        matches!(err, OpenChannelError::PathTooLong { len: 104, .. }),
        "bind must refuse a 104-byte socket path as PathTooLong; got {err:?}, which means bind \
         does not check the length first."
    );
    assert!(
        !over.exists(),
        "bind must check the length before touching the filesystem; {} was created.",
        over.display()
    );
}

#[test]
fn the_client_refuses_an_over_long_path() {
    let over = dir_of_len(DIR_AT_LIMIT + 1);
    let err = err_of(OpenClient::connect(&over), "connecting to a 104-byte path");
    assert!(
        matches!(err, OpenChannelError::PathTooLong { len: 104, .. }),
        "connect must refuse a 104-byte socket path as PathTooLong; got {err:?}. NotListening or \
         Io means it tried the socket without checking the length."
    );

    let launched = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&launched);
    let result = OpenClient::connect_or_launch(
        &over,
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
        LAUNCH_WAIT,
    );
    let err = err_of(result, "connect_or_launch on a 104-byte path");
    assert!(
        matches!(err, OpenChannelError::PathTooLong { len: 104, .. }),
        "connect_or_launch must refuse a 104-byte socket path as PathTooLong; got {err:?}."
    );
    assert_eq!(
        launched.load(Ordering::SeqCst),
        0,
        "connect_or_launch must not launch the app for a path no app could listen on."
    );
}

#[test]
fn a_request_is_taken_queued_and_wakes() {
    let state = fresh_state();
    let (wake, wakes) = counting_wake();
    let listener = OpenListener::bind(&state, wake).expect("bind failed");
    let req = request("/abs/queued.md");
    assert_taken(&round_trip(&state, &req), "a plain request");
    assert_eq!(
        listener.drain_requests(),
        vec![req],
        "a taken request must be queued as sent, before Taken is replied: empty means it was not \
         queued, a different request means a field was lost on the wire."
    );
    assert!(
        wakes.load(Ordering::SeqCst) >= 1,
        "queueing a request must call wake before Taken is replied, so the front-end drains it; \
         the wake count is 0."
    );
    assert_eq!(
        listener.drain_requests(),
        Vec::new(),
        "a drain must empty the queue."
    );
}

#[test]
fn requests_drain_in_arrival_order() {
    let state = fresh_state();
    let listener = bind(&state);
    let first = request("/abs/first.md");
    let second = request("/abs/second.md");
    assert_taken(&round_trip(&state, &first), "the first request");
    assert_taken(&round_trip(&state, &second), "the second request");
    assert_eq!(
        listener.drain_requests(),
        vec![first, second],
        "requests must drain in the order they were taken."
    );
}

/// Connects a client to `state`, sends the wait `req`, and returns the client once it has read
/// `Taken`, for the wait's final reply.
fn send_wait(state: &Path, req: &OpenRequest) -> OpenClient {
    let mut client = OpenClient::connect(state)
        .unwrap_or_else(|e| panic!("OpenClient::connect({}) failed: {e:?}", state.display()));
    client
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    client.send(req).expect("send failed");
    let reply = client
        .read_reply()
        .expect("read_reply failed, such as by timing out with no reply")
        .expect("the listener closed the connection without a reply");
    assert_taken(&reply, "a wait for a file");
    client
}

/// The one request `listener` takes within [`REPLY_WAIT`], polled, since a wait is answered
/// `Taken` before it is queued.
fn drain_one_taken(listener: &OpenListener, what: &str) -> TakenRequest {
    let deadline = Instant::now() + REPLY_WAIT;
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
        assert!(
            Instant::now() < deadline,
            "{what} was answered Taken but never queued within {REPLY_WAIT:?}."
        );
        thread::sleep(Duration::from_millis(10));
    }
}

/// The client's next reply, failing with `what` on a read error.
fn next_reply(client: &mut OpenClient, what: &str) -> Option<OpenReply> {
    client
        .read_reply()
        .unwrap_or_else(|e| panic!("reading {what} failed, such as by timing out: {e:?}"))
}

fn wait_request(path: &str) -> OpenRequest {
    OpenRequest {
        wait: true,
        ..request(path)
    }
}

#[test]
fn a_wait_is_taken_and_answered_when_it_ends() {
    let state = fresh_state();
    let listener = bind(&state);
    let req = wait_request("/abs/waited.md");
    let mut client = send_wait(&state, &req);

    let taken = drain_one_taken(&listener, "a wait for a file");
    assert_eq!(
        taken.request, req,
        "the drained wait must carry the request as sent; a different one means a field was \
         lost on the wire."
    );
    let wait = taken.wait.unwrap_or_else(|| {
        panic!(
            "a wait must drain holding its connection as an OpenWait; None means the listener \
             queued it as a plain request and closed the connection, so the command can never \
             learn how the wait ended."
        )
    });

    wait.end(0);
    assert_eq!(
        next_reply(&mut client, "the wait's final reply"),
        Some(OpenReply::WaitEnded { status: 0 }),
        "end(0) must send the command WaitEnded with status 0. Status 1 means end ignores its \
         status; None means it closed the connection without a reply."
    );
    assert_eq!(
        next_reply(&mut client, "what follows the final reply"),
        None,
        "after WaitEnded the listener must close the connection; another reply means the wait \
         answered twice, as a Drop that writes after end would."
    );
}

#[test]
fn a_dropped_wait_answers_1() {
    let state = fresh_state();
    let listener = bind(&state);
    let mut client = send_wait(&state, &wait_request("/abs/dropped.md"));

    let taken = drain_one_taken(&listener, "a wait for a file");
    let wait = taken
        .wait
        .expect("premise: a wait for a file must drain holding its OpenWait");
    drop(wait);
    assert_eq!(
        next_reply(&mut client, "the dropped wait's final reply"),
        Some(OpenReply::WaitEnded { status: 1 }),
        "a wait dropped without end, as by a tab that closes, must answer WaitEnded with status \
         1. None means Drop closed the connection without a reply, which the command also \
         reads as 1 but only by accident; status 0 means a lost wait reads as a closed buffer."
    );
}

#[test]
fn a_wait_without_a_file_is_refused_and_not_queued() {
    let state = fresh_state();
    let listener = bind(&state);
    let directory = base().join(fresh_state());
    std::fs::create_dir(&directory).expect("failed to create the directory to wait for");
    let rows = [
        (
            "a wait for a directory",
            OpenRequest {
                path: Some(directory.clone()),
                wait: true,
                session_id: None,
                ..OpenRequest::default()
            },
        ),
        (
            "a wait with no path",
            OpenRequest {
                path: None,
                wait: true,
                session_id: None,
                ..OpenRequest::default()
            },
        ),
    ];
    for (what, req) in rows {
        let reply = round_trip(&state, &req);
        assert!(
            matches!(
                &reply,
                OpenReply::Error { code: ErrorCode::BadRequest, message }
                    if message.contains("--wait")
            ),
            "{what} must be answered BadRequest with a message naming --wait, since only a file \
             has a buffer to wait on; got {reply:?}. Taken means the listener checks only that \
             the wait is well-formed."
        );
        thread::sleep(Duration::from_millis(300));
        let queued = listener.drain_taken();
        assert!(
            queued.is_empty(),
            "{what} was refused, so it must not be queued; the drain holds {queued:?}."
        );
    }
}

#[test]
fn a_wait_knows_when_its_command_hangs_up() {
    let state = fresh_state();
    let listener = bind(&state);
    let client = send_wait(&state, &wait_request("/abs/hangup.md"));
    let wait = drain_one_taken(&listener, "a wait for a file")
        .wait
        .expect("premise: a wait for a file must drain holding its OpenWait");

    assert!(
        wait.is_connected(),
        "is_connected must be true while the command holds its end of the connection open; \
         false means it reports a hang-up that did not happen, which would drop a live wait."
    );

    drop(client);
    let deadline = Instant::now() + REPLY_WAIT;
    while wait.is_connected() {
        assert!(
            Instant::now() < deadline,
            "is_connected must turn false once the command has closed its end; after \
             {REPLY_WAIT:?} it is still true, so a killed command's wait is never noticed."
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_malformed_request_is_refused() {
    let state = fresh_state();
    let listener = bind(&state);
    let socket = listener.socket_path().to_owned();

    // The control: the raw route takes a well-formed line, and ignores an unknown key.
    assert_taken(
        &raw_round_trip(
            &socket,
            "{\"command\":\"open-file\",\"path\":\"/abs/raw.md\",\"from_the_future\":1}\n",
        ),
        "a raw line with an unknown key",
    );
    assert_eq!(
        listener.drain_requests(),
        vec![OpenRequest {
            path: Some(PathBuf::from("/abs/raw.md")),
            wait: false,
            session_id: None,
            ..OpenRequest::default()
        }],
        "a raw line with only a path must queue that path with no wait and no session ID."
    );

    let rows = [
        ("a line that is not JSON", "not json\n"),
        (
            "a relative path",
            "{\"command\":\"open-file\",\"path\":\"relative.md\"}\n",
        ),
    ];
    for (what, line) in rows {
        assert_refused(&raw_round_trip(&socket, line), what);
        assert_eq!(
            listener.drain_requests(),
            Vec::new(),
            "{what} must not be queued; a queued request means it was taken anyway."
        );
    }
    assert_taken(
        &round_trip(&state, &request("/abs/after.md")),
        "a request after the refused ones",
    );
}

/// The listener reads a request's `command` before its fields: an `open-file` request is taken,
/// one naming another command is answered `NotImplemented`, and one naming none, or naming it
/// with something other than a string, is answered `BadRequest`. None of the last three is
/// queued. `OpenClient::send` names `open-file` on the line it writes.
#[test]
fn a_request_names_its_command() {
    let state = fresh_state();
    let listener = bind(&state);
    let socket = listener.socket_path().to_owned();

    let line = "{\"command\":\"open-file\",\"path\":\"/abs/a.md\"}\n";
    assert_taken(&raw_round_trip(&socket, line), "a raw open-file request");
    assert_eq!(
        listener.drain_requests(),
        vec![OpenRequest {
            path: Some(PathBuf::from("/abs/a.md")),
            wait: false,
            session_id: None,
            ..OpenRequest::default()
        }],
        "an open-file request with only a path must queue that path with no wait and no session \
         ID; empty means the listener took it without queueing it."
    );

    let rows = [
        (
            "a request with no command",
            "{\"path\":\"/abs/b.md\"}\n",
            ErrorCode::BadRequest,
            None,
        ),
        (
            "a request for list-windows",
            "{\"command\":\"list-windows\"}\n",
            ErrorCode::NotImplemented,
            Some("list-windows"),
        ),
        (
            "a request whose command is a number",
            "{\"command\":7,\"path\":\"/abs/d.md\"}\n",
            ErrorCode::BadRequest,
            None,
        ),
    ];
    for (what, line, code, named) in rows {
        let reply = raw_round_trip(&socket, line);
        let OpenReply::Error { code: got, message } = &reply else {
            panic!(
                "{what} must be answered Error with code {code:?}; got {reply:?}. Taken means \
                 the listener read it as an open-file request."
            );
        };
        assert_eq!(
            *got, code,
            "{what} must be answered with code {code:?}; it got {got:?} with message {message:?}."
        );
        assert!(
            !message.is_empty() && named.is_none_or(|name| message.contains(name)),
            "{what} must be answered with a message naming {named:?}; the message is {message:?}."
        );
        assert_eq!(
            listener.drain_requests(),
            Vec::new(),
            "{what} was answered Error, so it must not be queued; a queued request means the \
             listener took it as an open anyway."
        );
    }

    let captured = fresh_state();
    std::fs::create_dir_all(&captured).expect("failed to create the state dir");
    let raw = UnixListener::bind(captured.join(OPEN_SOCKET_NAME))
        .expect("failed to bind the raw listener");
    let req = request("/abs/e.md");
    let mut client = OpenClient::connect(&captured)
        .unwrap_or_else(|e| panic!("OpenClient::connect to the raw listener failed: {e:?}"));
    client.send(&req).expect("send failed");
    let (stream, _) = raw.accept().expect("accept on the raw listener failed");
    stream
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    let mut sent = String::new();
    BufReader::new(stream)
        .read_line(&mut sent)
        .expect("reading the line OpenClient::send wrote failed");
    let value: serde_json::Value = serde_json::from_str(&sent)
        .unwrap_or_else(|e| panic!("OpenClient::send wrote {sent:?}, which is not JSON: {e}"));
    assert_eq!(
        value.get("command").and_then(serde_json::Value::as_str),
        Some("open-file"),
        "OpenClient::send must name the open-file command on its line; it wrote {sent:?}. No \
         command means the listener answers it BadRequest."
    );
    let fields: OpenRequest = serde_json::from_value(value)
        .unwrap_or_else(|e| panic!("the line {sent:?} does not read as an OpenRequest: {e}"));
    assert_eq!(
        fields, req,
        "OpenClient::send must carry the request's fields beside its command; the line was \
         {sent:?}."
    );
}

#[test]
fn an_oversized_request_is_refused() {
    let state = fresh_state();
    let listener = bind(&state);

    // The control: a long request under the cap is taken.
    let long = format!("/{}", "a".repeat(32 * 1024));
    let req = request(&long);
    assert_taken(&round_trip(&state, &req), "a 32 KiB request");
    assert_eq!(listener.drain_requests(), vec![req]);

    let line = format!("{{\"path\":\"/{}\"}}\n", "a".repeat(1024 * 1024));
    let stream = UnixStream::connect(listener.socket_path()).expect("failed to connect");
    stream
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    let mut writer = stream.try_clone().expect("failed to clone the stream");
    // The listener stops reading at its cap, so this write may end in EPIPE.
    thread::spawn(move || {
        let _ = writer.write_all(line.as_bytes());
    });
    let reply = read_reply_line(stream);
    assert_refused(&reply, "a 1 MiB request");
    assert_eq!(
        listener.drain_requests(),
        Vec::new(),
        "a request over the size cap must not be queued."
    );
}

#[test]
fn a_stalled_client_does_not_hold_up_another() {
    let state = fresh_state();
    let listener = bind(&state);
    let mut stalled = UnixStream::connect(listener.socket_path()).expect("failed to connect");
    let started = Instant::now();
    assert_taken(
        &round_trip(&state, &request("/abs/second.md")),
        "a request behind a client that sends nothing",
    );
    stalled
        .set_nonblocking(true)
        .expect("set_nonblocking failed");
    let mut buf = [0u8; 256];
    match stalled.read(&mut buf) {
        Err(e) if e.kind() == ErrorKind::WouldBlock => {}
        other => panic!(
            "the stalled client must still be open and unanswered after the other request, {:?} \
             after it connected; got {other:?}. Ok(0) means it was closed, Ok(n) that it was \
             answered, either of which a listener serving connections one at a time does after \
             its read timeout.",
            started.elapsed()
        ),
    }
    drop(listener);
}

#[test]
fn a_silent_client_is_let_go() {
    let state = fresh_state();
    let listener = bind(&state);
    let stream = UnixStream::connect(listener.socket_path()).expect("failed to connect");
    stream
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    let mut line = String::new();
    let read = BufReader::new(stream).read_line(&mut line);
    match read {
        Ok(0) => {}
        Ok(_) => {
            let reply: Result<OpenReply, _> = serde_json::from_str(&line);
            assert!(
                matches!(reply, Ok(OpenReply::Error { .. })),
                "a client that sends nothing may only be refused or closed; got {line:?}."
            );
        }
        Err(e) => panic!(
            "a client that sends nothing must be closed or refused once the listener's request \
             timeout passes; after {REPLY_WAIT:?} it is still waiting ({e}), so a silent client \
             holds a thread forever."
        ),
    }
    assert_eq!(listener.drain_requests(), Vec::new());
}

#[test]
fn a_stale_socket_is_replaced() {
    let state = fresh_state();
    std::fs::create_dir_all(&state).expect("failed to create the state dir");
    let socket = state.join(OPEN_SOCKET_NAME);
    drop(UnixListener::bind(&socket).expect("failed to bind the stale listener"));
    assert!(
        socket.symlink_metadata().is_ok(),
        "premise: a dropped std UnixListener must leave its socket file behind."
    );
    let listener = OpenListener::bind(&state, noop_wake()).unwrap_or_else(|e| {
        panic!("bind over a stale socket must remove it and succeed; got {e:?}")
    });
    assert_taken(
        &round_trip(&state, &request("/abs/stale.md")),
        "a request to a listener bound over a stale socket",
    );
    drop(listener);
}

#[test]
fn a_socket_of_another_kind_is_left_alone() {
    let state = fresh_state();
    std::fs::create_dir_all(&state).expect("failed to create the state dir");
    let socket = state.join(OPEN_SOCKET_NAME);
    let datagram = UnixDatagram::bind(&socket).expect("failed to bind the datagram socket");
    let inode = socket
        .symlink_metadata()
        .expect("no datagram socket file")
        .ino();
    match UnixStream::connect(&socket) {
        Err(e) if e.kind() != ErrorKind::ConnectionRefused => {}
        other => panic!(
            "premise: a stream connect to a live datagram socket must fail with an error other \
             than ConnectionRefused (EPROTOTYPE); got {other:?}. Ok or ConnectionRefused means \
             this socket cannot tell a live socket of another kind from a stale one."
        ),
    }
    match OpenListener::bind(&state, noop_wake()) {
        Err(OpenChannelError::Io(_)) => {}
        Ok(_) => panic!(
            "bind over a live datagram socket must fail with Io; it succeeded, so it removed a \
             socket whose connect failed with an error other than a refusal."
        ),
        Err(e) => panic!(
            "bind over a live datagram socket must fail with Io; got {e:?}. InUse would mean the \
             connect was taken as success, NotListening that the error was renamed."
        ),
    }
    let after = socket.symlink_metadata().unwrap_or_else(|e| {
        panic!("bind must leave the datagram socket in place; its file is gone ({e}).")
    });
    assert_eq!(
        after.ino(),
        inode,
        "bind must leave the datagram socket's file in place; a new inode means it was removed \
         and another socket bound at the path."
    );
    drop(datagram);
}

#[test]
fn a_file_that_is_not_a_socket_is_left_alone() {
    let state = fresh_state();
    std::fs::create_dir_all(&state).expect("failed to create the state dir");
    let socket = state.join(OPEN_SOCKET_NAME);
    let contents = "a regular file where the socket belongs\n";
    std::fs::write(&socket, contents).expect("failed to write the regular file");
    match OpenListener::bind(&state, noop_wake()) {
        Err(OpenChannelError::Io(_)) => {}
        Ok(_) => panic!(
            "bind over a regular file must fail with Io; it succeeded, so it removed a file that \
             is not a socket."
        ),
        Err(e) => panic!("bind over a regular file must fail with Io; got {e:?}."),
    }
    let meta = socket
        .symlink_metadata()
        .unwrap_or_else(|e| panic!("bind must leave the regular file in place; it is gone ({e})."));
    assert!(
        meta.file_type().is_file(),
        "bind must leave the regular file as it was; the path now holds {:?}, so it was removed \
         and replaced.",
        meta.file_type()
    );
    assert_eq!(
        std::fs::read_to_string(&socket).expect("failed to read the regular file back"),
        contents,
        "bind must not change the regular file's contents."
    );
}

#[test]
fn a_live_listener_is_not_stolen() {
    let state = fresh_state();
    let first = bind(&state);
    let inode = std::fs::metadata(first.socket_path())
        .expect("no socket file")
        .ino();
    let err = err_of(
        OpenListener::bind(&state, noop_wake()),
        "a second bind on a live socket",
    );
    assert!(
        matches!(err, OpenChannelError::InUse(_)),
        "a second bind on a live listener's socket must be InUse; got {err:?}."
    );
    assert_eq!(
        std::fs::metadata(first.socket_path())
            .expect("the socket file is gone")
            .ino(),
        inode,
        "a refused bind must leave the live listener's socket file in place."
    );
    let req = request("/abs/first.md");
    assert_taken(
        &round_trip(&state, &req),
        "a request after a refused second bind",
    );
    assert_eq!(first.drain_requests(), vec![req]);
}

#[test]
fn dropping_the_listener_removes_its_socket() {
    let state = fresh_state();
    let listener = bind(&state);
    let socket = listener.socket_path().to_owned();
    drop(listener);
    assert!(
        socket.symlink_metadata().is_err(),
        "dropping the listener must remove its socket file {}.",
        socket.display()
    );
    let err = err_of(
        OpenClient::connect(&state),
        "connecting after the listener was dropped",
    );
    assert!(
        matches!(err, OpenChannelError::NotListening(_)),
        "connecting where no listener is must be NotListening; got {err:?}."
    );
}

#[test]
fn dropping_a_replaced_listener_keeps_its_successor() {
    let state = fresh_state();
    let first = bind(&state);
    let socket = first.socket_path().to_owned();
    std::fs::remove_file(&socket).expect("failed to remove the first socket");
    let second = bind(&state);
    drop(first);
    assert!(
        socket.symlink_metadata().is_ok(),
        "dropping a listener whose socket file was replaced must leave the successor's file; it \
         is gone, so Drop unlinks whatever is at the path."
    );
    let req = request("/abs/successor.md");
    assert_taken(&round_trip(&state, &req), "a request to the successor");
    assert_eq!(second.drain_requests(), vec![req]);
}

#[test]
fn the_socket_is_private_to_the_user() {
    let state = fresh_state();
    let listener = bind(&state);
    let mode = std::fs::metadata(listener.socket_path())
        .expect("no socket file")
        .permissions()
        .mode();
    assert_eq!(
        mode & 0o777,
        0o600,
        "the socket must be mode 0600, so no other user can send a request; it is {:o}.",
        mode & 0o777
    );
}

/// A state dir that grants its group or others anything is made `0700` before the socket is
/// bound in it, so no other user can reach the socket before its own `chmod`.
#[test]
fn binding_tightens_a_wider_state_dir() {
    let state = fresh_state();
    std::fs::create_dir_all(&state).expect("failed to create the state dir");
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o755))
        .expect("failed to widen the state dir");

    let listener = match OpenListener::bind(&state, noop_wake()) {
        Ok(listener) => listener,
        Err(e) => panic!(
            "bind must make a 0755 state dir private and then listen in it, but failed with \
             {e:?}. An Io error of kind PermissionDenied means it refused the dir as not private \
             without first tightening it."
        ),
    };
    let mode = std::fs::metadata(&state)
        .expect("the state dir must exist")
        .permissions()
        .mode();
    assert_eq!(
        mode & 0o777,
        0o700,
        "bind must leave the state dir 0700, so no other user can enter it to reach the socket; \
         it is {:o}, which means bind listened in a dir it did not make private.",
        mode & 0o777
    );
    drop(listener);
}

#[test]
fn connect_or_launch_waits_for_a_launched_app() {
    let state = fresh_state();
    let launched = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&launched);
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let (drained_tx, drained_rx) = mpsc::channel::<Vec<OpenRequest>>();
    let app_state = state.clone();
    let launch = move || {
        counted.fetch_add(1, Ordering::SeqCst);
        thread::spawn(move || {
            thread::sleep(LAUNCH_DELAY);
            let listener = bind(&app_state);
            let _ = stop_rx.recv();
            let _ = drained_tx.send(listener.drain_requests());
        });
        Ok(())
    };
    let started = Instant::now();
    let mut client = match OpenClient::connect_or_launch(&state, launch, LAUNCH_WAIT) {
        Ok(client) => client,
        Err(e) => panic!(
            "connect_or_launch must connect once the launched app binds, {LAUNCH_DELAY:?} after \
             the launch; got {e:?} after {:?}. NotListening means it did not retry until the \
             timeout.",
            started.elapsed()
        ),
    };
    assert_eq!(
        launched.load(Ordering::SeqCst),
        1,
        "launch must run exactly once."
    );
    let req = request("/abs/launched.md");
    client
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    client.send(&req).expect("send failed");
    let reply = client
        .read_reply()
        .expect("read_reply failed")
        .expect("no reply");
    assert_taken(&reply, "a request to the launched app");
    stop_tx.send(()).expect("the app thread is gone");
    let drained = drained_rx
        .recv_timeout(REPLY_WAIT)
        .expect("the app thread sent nothing");
    assert_eq!(
        drained,
        vec![req],
        "the launched app must have queued the request."
    );
}

#[test]
fn connect_or_launch_gives_up_after_its_timeout() {
    let state = fresh_state();
    let launched = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&launched);
    let timeout = Duration::from_millis(300);
    let started = Instant::now();
    let result = OpenClient::connect_or_launch(
        &state,
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
        timeout,
    );
    let elapsed = started.elapsed();
    let err = err_of(result, "connect_or_launch with an app that never listens");
    assert!(
        matches!(err, OpenChannelError::NotListening(_)),
        "an app that never listens must end in NotListening; got {err:?}."
    );
    assert!(
        elapsed >= timeout,
        "connect_or_launch must keep retrying until its {timeout:?} timeout; it gave up after \
         {elapsed:?}."
    );
    assert_eq!(
        launched.load(Ordering::SeqCst),
        1,
        "launch must run exactly once."
    );
}

#[test]
fn connect_or_launch_does_not_launch_a_running_app() {
    let state = fresh_state();
    let listener = bind(&state);
    let launched = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&launched);
    let mut client = OpenClient::connect_or_launch(
        &state,
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
        LAUNCH_WAIT,
    )
    .unwrap_or_else(|e| panic!("connect_or_launch to a live listener failed: {e:?}"));
    assert_eq!(
        launched.load(Ordering::SeqCst),
        0,
        "connect_or_launch must not launch the app when the first connect succeeds."
    );
    let req = request("/abs/running.md");
    client
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    client.send(&req).expect("send failed");
    let reply = client
        .read_reply()
        .expect("read_reply failed")
        .expect("no reply");
    assert_taken(&reply, "a request to the running app");
    assert_eq!(listener.drain_requests(), vec![req]);
}

#[test]
fn a_launch_failure_is_returned_at_once() {
    let state = fresh_state();
    let marker = "launch-failed-marker";
    let started = Instant::now();
    let result = OpenClient::connect_or_launch(
        &state,
        move || Err(std::io::Error::other(marker)),
        LAUNCH_WAIT,
    );
    let elapsed = started.elapsed();
    let err = err_of(result, "connect_or_launch with a failing launch");
    assert!(
        matches!(&err, OpenChannelError::Launch(e) if e.to_string().contains(marker)),
        "a failing launch must be returned as Launch carrying its error; got {err:?}."
    );
    assert!(
        elapsed < LAUNCH_WAIT / 2,
        "a failing launch must be returned at once, not after polling toward the {LAUNCH_WAIT:?} \
         timeout; it took {elapsed:?}."
    );
}

/// How often a test polls a drain or a reply it waits for.
const POLL: Duration = Duration::from_millis(10);

/// How long a test waits before it asserts that nothing was queued.
const ABSENCE_SETTLE: Duration = Duration::from_millis(200);

/// The IDs of the windows and tabs [`window_listener`] submits.
struct Submitted {
    w1: WindowId,
    w2: WindowId,
    t1: TabId,
    t2: TabId,
    t3: TabId,
}

/// A listener on `state` answering from a store in its own temp dir, to which W1 `[T1, T2]`,
/// `T2` selected, then W2 `[T3]` are submitted, every tab a core tab with nothing posted, and
/// W2 set focused. Keep the temp dir alive while the listener answers.
fn window_listener(state: &Path) -> (OpenListener, Submitted, tempfile::TempDir) {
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
    let listener = bind(state);
    listener.answer_windows_from(store);
    (listener, ids, dir)
}

/// Writes `line` raw to `socket` and returns the one reply line, parsed, after asserting it
/// round-trips: re-serialized, it is the object the listener wrote, so it lacks no key.
fn raw_query(socket: &Path, line: &str) -> OpenReply {
    let mut stream = UnixStream::connect(socket)
        .unwrap_or_else(|e| panic!("failed to connect to {}: {e}", socket.display()));
    stream
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    stream
        .write_all(format!("{line}\n").as_bytes())
        .expect("failed to write the raw request");
    let mut text = String::new();
    BufReader::new(stream)
        .read_line(&mut text)
        .expect("reading the reply failed, such as by timing out with no reply");
    let reply: OpenReply = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("the reply {text:?} to {line} is not one OpenReply line: {e}"));
    let written: serde_json::Value =
        serde_json::from_str(&text).expect("a line that parses as an OpenReply is JSON");
    assert_eq!(
        serde_json::to_value(&reply).expect("an OpenReply serializes"),
        written,
        "the reply to {line} must carry every key of its variant; the listener wrote {text:?}, \
         which reads back as {reply:?} only by defaulting what it left out"
    );
    reply
}

/// The one reply `query` is answered with, sent through [`OpenClient::send_query`].
fn send_query(state: &Path, query: &WindowQuery) -> OpenReply {
    let mut client = OpenClient::connect(state)
        .unwrap_or_else(|e| panic!("OpenClient::connect({}) failed: {e:?}", state.display()));
    client
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    client.send_query(query).expect("send_query failed");
    next_reply(&mut client, &format!("the reply to {query:?}")).unwrap_or_else(|| {
        panic!("the listener closed the connection without replying to {query:?}")
    })
}

/// A client that sent `command` through [`OpenClient::send_command`] and read its first reply.
fn send_command(state: &Path, command: &WindowCommand) -> (OpenClient, OpenReply) {
    let mut client = OpenClient::connect(state)
        .unwrap_or_else(|e| panic!("OpenClient::connect({}) failed: {e:?}", state.display()));
    client
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    client.send_command(command).expect("send_command failed");
    let reply =
        next_reply(&mut client, &format!("the first reply to {command:?}")).unwrap_or_else(|| {
            panic!("the listener closed the connection without replying to {command:?}")
        });
    (client, reply)
}

/// What `listener` queues until `count` items arrive, polled for up to [`REPLY_WAIT`], since a
/// command is answered `Taken` before it is queued.
fn drain_queued(listener: &OpenListener, count: usize, what: &str) -> Vec<Queued> {
    let deadline = Instant::now() + REPLY_WAIT;
    let mut queued = Vec::new();
    loop {
        queued.extend(listener.drain_queued());
        if queued.len() >= count {
            return queued;
        }
        assert!(
            Instant::now() < deadline,
            "{what} must queue {count} items within {REPLY_WAIT:?}; the drains held {queued:?}."
        );
        thread::sleep(POLL);
    }
}

/// Asserts `reply` is `Error` with `code` and a message holding each of `named`.
fn assert_error(reply: &OpenReply, code: ErrorCode, named: &[&str], what: &str) {
    let OpenReply::Error { code: got, message } = reply else {
        panic!("{what} must be answered Error with code {code:?}; got {reply:?}.");
    };
    assert_eq!(
        *got, code,
        "{what} must be answered with code {code:?}; it got {got:?} with message {message:?}."
    );
    assert!(
        named.iter().all(|name| message.contains(name)),
        "{what} must be answered with a message naming {named:?}; the message is {message:?}."
    );
}

/// C1: `list-` and `get-` are answered from the windows last submitted to the attached store,
/// with the focused window last set there, each reply carrying every key of its variant.
#[test]
fn list_and_get_answer_from_the_submitted_windows() {
    let state = fresh_state();
    let (listener, ids, _dir) = window_listener(&state);
    let socket = listener.socket_path().to_owned();
    let Submitted { w1, w2, t1, t2, t3 } = ids;
    let line = |query: &WindowQuery| serde_json::to_string(query).expect("a query serializes");

    assert_eq!(
        raw_query(&socket, &line(&WindowQuery::ListWindows)),
        OpenReply::Windows {
            windows: vec![
                WindowRow {
                    id: w1,
                    frontmost: true,
                    focused: false,
                },
                WindowRow {
                    id: w2,
                    frontmost: false,
                    focused: true,
                },
            ],
        },
        "list-windows must list W1 {w1} frontmost, then W2 {w2} focused, as submitted and set"
    );
    assert_eq!(
        raw_query(
            &socket,
            &format!("{{\"command\":\"get-window\",\"window\":\"{w2}\"}}")
        ),
        OpenReply::Window(OpenWindow {
            id: w2,
            frontmost: false,
            focused: true,
            tabs: vec![OpenTab {
                id: t3,
                active: true,
                session: None,
            }],
        }),
        "get-window W2 {w2} must answer W2 itself, not frontmost, focused, its one tab T3 {t3} \
         active; W1's ID or tabs means the window was not found by its ID"
    );
    assert_eq!(
        raw_query(&socket, "{\"command\":\"list-tabs\"}"),
        OpenReply::Tabs {
            tabs: vec![TabRow { id: t1 }, TabRow { id: t2 }, TabRow { id: t3 }],
        },
        "list-tabs with no window must list every tab, W1's T1 {t1} and T2 {t2} then W2's T3 {t3}"
    );
    assert_eq!(
        raw_query(&socket, &line(&WindowQuery::ListTabs { window: Some(w1) })),
        OpenReply::Tabs {
            tabs: vec![TabRow { id: t1 }, TabRow { id: t2 }],
        },
        "list-tabs W1 {w1} must list W1's tabs alone, T1 {t1} and T2 {t2}; T3 {t3} too means the \
         window was ignored"
    );
    assert_eq!(
        raw_query(
            &socket,
            &format!("{{\"command\":\"get-tab\",\"tab\":\"{t1}\"}}")
        ),
        OpenReply::Tab {
            id: t1,
            session: None,
            window: w1,
            active: false,
        },
        "get-tab T1 {t1} must answer its window W1 {w1}, no session, and not active, since W1 \
         selects T2"
    );
    assert_eq!(
        raw_query(&socket, &line(&WindowQuery::GetTab { tab: t3 })),
        OpenReply::Tab {
            id: t3,
            session: None,
            window: w2,
            active: true,
        },
        "get-tab T3 {t3} must answer its window W2 {w2}, no session, and active; W1 means the \
         frontmost window was answered instead of the tab's"
    );
}

/// C2: an ID that names no window or tab is answered `not-found`, naming the ID.
#[test]
fn an_id_naming_nothing_is_not_found() {
    let state = fresh_state();
    let (_listener, _ids, _dir) = window_listener(&state);
    let (u, u_tab) = (WindowId::random(), TabId::random());
    let rows = [
        (
            format!("get-window {u}"),
            WindowQuery::GetWindow { window: u },
            u.to_string(),
        ),
        (
            format!("list-tabs {u}"),
            WindowQuery::ListTabs { window: Some(u) },
            u.to_string(),
        ),
        (
            format!("get-tab {u_tab}"),
            WindowQuery::GetTab { tab: u_tab },
            u_tab.to_string(),
        ),
    ];
    for (what, query, id) in rows {
        assert_error(
            &send_query(&state, &query),
            ErrorCode::NotFound,
            &[&id],
            &format!("{what}, an ID no window or tab holds,"),
        );
    }
}

/// C3: with no store attached, `list-` and `get-` are answered `not-implemented`, naming the
/// command, rather than as if no window were open.
#[test]
fn list_and_get_without_a_store_are_not_implemented() {
    let state = fresh_state();
    let _listener = bind(&state);
    let tab = TabId::random();
    for (query, name) in [
        (WindowQuery::ListWindows, "list-windows"),
        (WindowQuery::GetTab { tab }, "get-tab"),
    ] {
        assert_error(
            &send_query(&state, &query),
            ErrorCode::NotImplemented,
            &[name],
            &format!("{name} to a listener with no store"),
        );
    }
}

/// C4: a listener that does not take window commands answers each `not-implemented`, naming
/// the command, and queues none.
#[test]
fn window_commands_are_not_implemented_unless_taken() {
    let state = fresh_state();
    let (listener, ids, _dir) = window_listener(&state);
    for (command, name) in [
        (
            WindowCommand::NewWindow {
                session: None,
                dir: None,
                machine: None,
            },
            "new-window",
        ),
        (WindowCommand::CloseTab { tab: ids.t1 }, "close-tab"),
    ] {
        let (_client, reply) = send_command(&state, &command);
        assert_error(
            &reply,
            ErrorCode::NotImplemented,
            &[name],
            &format!("{name} to a listener that takes no window command"),
        );
    }
    thread::sleep(ABSENCE_SETTLE);
    let queued = listener.drain_queued();
    assert!(
        queued.is_empty(),
        "commands answered not-implemented must not be queued; the drain holds {queued:?}."
    );
}

/// C5: a taken command is answered `Taken` and queued after the open request before it, and the
/// front-end's `done` reaches its client as `Done`, the last reply.
#[test]
fn a_taken_command_joins_the_open_requests_in_order() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();
    let (w1, t9) = (WindowId::random(), TabId::random());
    let open = request("/abs/before-the-command.md");
    assert_taken(&round_trip(&state, &open), "an open-file request");
    let command = WindowCommand::NewTab {
        window: Some(w1),
        session: None,
        dir: None,
        machine: None,
    };
    let (mut client, reply) = send_command(&state, &command);
    assert_taken(
        &reply,
        "a new-tab command to a listener that takes commands",
    );

    let mut queued = drain_queued(&listener, 2, "an open-file request then a new-tab").into_iter();
    let (first, second) = (queued.next(), queued.next());
    let taken = match (first, second) {
        (Some(Queued::Open(taken)), Some(Queued::Command(taken_command)))
            if taken.request == open && taken_command.command == command =>
        {
            drop(taken);
            taken_command
        }
        other => panic!(
            "the queue must hold the open-file request {open:?} then the command {command:?}, \
             in arrival order; it holds {other:?}."
        ),
    };
    taken.done(None, Some(w1), Some(t9));
    assert_eq!(
        next_reply(&mut client, "the command's answer"),
        Some(OpenReply::Done {
            session: None,
            window: Some(w1),
            tab: Some(t9),
        }),
        "done(W1 {w1}, T9 {t9}) must reach the command's client as Done with no session, W1 \
         and T9."
    );
    assert_eq!(
        next_reply(&mut client, "what follows Done"),
        None,
        "after Done the listener must close the connection; another reply means the command \
         answered twice, as a Drop that writes after done would."
    );
}

/// C6: a taken command answered with a failure reaches its client as that `Error`, and one
/// dropped unanswered as `Error` with `unreachable`.
#[test]
fn a_command_answers_its_failure_and_its_drop() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();

    let close = WindowCommand::CloseTab {
        tab: TabId::random(),
    };
    let (mut failed, reply) = send_command(&state, &close);
    assert_taken(&reply, "a close-tab command");
    let focus = WindowCommand::FocusWindow {
        window: WindowId::random(),
    };
    let (mut dropped, reply) = send_command(&state, &focus);
    assert_taken(&reply, "a focus-window command");

    let mut answered = None;
    let mut unanswered = None;
    for queued in drain_queued(&listener, 2, "two commands") {
        match queued {
            Queued::Command(taken) if taken.command == close => answered = Some(taken),
            Queued::Command(taken) if taken.command == focus => unanswered = Some(taken),
            other => panic!("the queue must hold the two commands sent; it holds {other:?}."),
        }
    }
    let (Some(answered), Some(unanswered)) = (answered, unanswered) else {
        panic!("the queue must hold close-tab and focus-window once each.");
    };

    answered.fail(ErrorCode::NotFound, "m".to_owned());
    assert_eq!(
        next_reply(&mut failed, "the failed command's answer"),
        Some(OpenReply::Error {
            code: ErrorCode::NotFound,
            message: "m".to_owned(),
        }),
        "fail(NotFound, \"m\") must reach the command's client as that Error."
    );
    drop(unanswered);
    let reply = next_reply(&mut dropped, "the dropped command's answer");
    assert!(
        matches!(
            &reply,
            Some(OpenReply::Error { code: ErrorCode::Unreachable, message }) if !message.is_empty()
        ),
        "a command dropped unanswered must reach its client as Error with code Unreachable and a \
         message; got {reply:?}. None means Drop closed the connection without a reply."
    );
}

/// C7: `drain_taken` returns the open requests alone, and a command it drains is answered
/// `unreachable` rather than left hanging.
#[test]
fn drain_taken_answers_a_command_it_drops() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();
    let open = request("/abs/beside-the-command.md");
    assert_taken(&round_trip(&state, &open), "an open-file request");
    let (mut client, reply) = send_command(
        &state,
        &WindowCommand::NewWindow {
            session: None,
            dir: None,
            machine: None,
        },
    );
    assert_taken(&reply, "a new-window command");
    client
        .set_read_timeout(Some(POLL))
        .expect("set_read_timeout failed");

    let deadline = Instant::now() + REPLY_WAIT;
    let mut drained = Vec::new();
    let answer = loop {
        drained.extend(
            listener
                .drain_taken()
                .into_iter()
                .map(|taken| taken.request),
        );
        match client.read_reply() {
            Ok(reply) => break reply,
            Err(OpenChannelError::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => panic!("reading the command's answer failed: {e:?}"),
        }
        assert!(
            Instant::now() < deadline,
            "a command drain_taken drains must be answered; none came within {REPLY_WAIT:?}, \
             so the command waits until its own timeout. drain_taken returned {drained:?}."
        );
    };
    assert_eq!(
        drained,
        vec![open],
        "drain_taken must return the open-file request alone; a second item means a command was \
         returned as an open request."
    );
    assert!(
        matches!(
            &answer,
            Some(OpenReply::Error {
                code: ErrorCode::Unreachable,
                ..
            })
        ),
        "a command drain_taken drains must be answered Error with code Unreachable; got \
         {answer:?}."
    );
}

/// C8: `focus-tab` focuses its window unless its request carries `focus_window` false.
#[test]
fn focus_tab_focuses_its_window_unless_told_not_to() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();
    let socket = listener.socket_path().to_owned();
    let tab = TabId::random();
    let rows = [
        (
            format!("{{\"command\":\"focus-tab\",\"tab\":\"{tab}\"}}"),
            true,
        ),
        (
            format!("{{\"command\":\"focus-tab\",\"tab\":\"{tab}\",\"focus_window\":false}}"),
            false,
        ),
    ];
    for (line, focus_window) in rows {
        assert_taken(&raw_round_trip(&socket, &format!("{line}\n")), &line);
        let queued = drain_queued(&listener, 1, &line);
        let expected = WindowCommand::FocusTab { tab, focus_window };
        assert!(
            matches!(queued.as_slice(), [Queued::Command(taken)] if taken.command == expected),
            "{line} must queue {expected:?}: focus_window is true when absent and false when the \
             request says so. The queue holds {queued:?}."
        );
    }
}

/// TK3: the listener hands a request line's `activation_token` on with the command or open
/// request it queues, and `None` when the line carries none.
#[test]
fn the_listener_hands_on_the_activation_token() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();
    let socket = listener.socket_path().to_owned();
    let window = WindowId::random();
    let command = format!("{{\"command\":\"focus-window\",\"window\":\"{window}\"");
    let open = "{\"command\":\"open-file\",\"path\":\"/abs/t.md\"".to_owned();
    let token = ",\"activation_token\":\"t\"";
    let rows = [
        (format!("{command}{token}}}"), true, Some("t")),
        (format!("{open}{token}}}"), false, Some("t")),
        (format!("{command}}}"), true, None),
        (format!("{open}}}"), false, None),
    ];
    for (line, is_command, expected) in rows {
        assert_taken(&raw_round_trip(&socket, &format!("{line}\n")), &line);
        let queued = drain_queued(&listener, 1, &line);
        let handed = match queued.as_slice() {
            [Queued::Command(taken)] if is_command => taken.activation_token.clone(),
            [Queued::Open(taken)] if !is_command => taken.activation_token.clone(),
            _ => panic!(
                "{line} must queue one {}; the queue holds {queued:?}.",
                if is_command {
                    "command"
                } else {
                    "open request"
                }
            ),
        };
        assert_eq!(
            handed.as_deref(),
            expected,
            "{line} must be queued with the activation token {expected:?}; it was queued with \
             {handed:?}. None for a line with a token means the listener drops it, so the \
             front-end raises without it."
        );
    }
}

/// SX15a. A listener that takes commands answers `bad-request` to a `new-tab` that carries both
/// `session` and `dir`, and queues it not.
#[test]
fn a_new_tab_with_both_session_and_dir_is_a_bad_request() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();
    let session = SessionId::random();
    let line = format!("{{\"command\":\"new-tab\",\"session\":\"{session}\",\"dir\":\"/abs\"}}\n");
    assert_error(
        &raw_round_trip(listener.socket_path(), &line),
        ErrorCode::BadRequest,
        &[],
        "a new-tab with both session and dir",
    );
    thread::sleep(ABSENCE_SETTLE);
    let queued = listener.drain_queued();
    assert!(
        queued.is_empty(),
        "a command answered bad-request must not be queued; the drain holds {queued:?}."
    );
}

/// SX15b. A `new-window` whose `dir` is relative is a bad request.
#[test]
fn a_new_window_with_a_relative_dir_is_a_bad_request() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();
    let reply = raw_round_trip(
        listener.socket_path(),
        "{\"command\":\"new-window\",\"dir\":\"rel\"}\n",
    );
    assert_error(
        &reply,
        ErrorCode::BadRequest,
        &[],
        "a new-window whose dir is relative",
    );
    let queued = listener.drain_queued();
    assert!(
        queued.is_empty(),
        "a command answered bad-request must not be queued; the drain holds {queued:?}."
    );
}

/// SX15c. `done` with a session reaches the command's client as `Done` naming that session.
#[test]
fn done_carries_the_attached_session() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();
    let command = WindowCommand::NewTab {
        window: None,
        session: None,
        dir: Some(PathBuf::from("/abs/project")),
        machine: None,
    };
    let (mut client, reply) = send_command(&state, &command);
    assert_taken(&reply, "a new-tab --dir command");
    let taken = match drain_queued(&listener, 1, "the new-tab").pop() {
        Some(Queued::Command(taken)) => taken,
        other => panic!("the queue must hold the new-tab command; it holds {other:?}."),
    };
    let (s, w, t) = (SessionId::random(), WindowId::random(), TabId::random());
    taken.done(Some(s), Some(w), Some(t));
    assert_eq!(
        next_reply(&mut client, "the command's answer"),
        Some(OpenReply::Done {
            session: Some(s),
            window: Some(w),
            tab: Some(t),
        }),
        "done(S {s}, W {w}, T {t}) must reach the command's client as Done naming S, W and T; \
         session None means done dropped the session it was given."
    );
}

/// SX15d. A `new-` command's `session` and `dir` read back through `session()` and `dir()`, and
/// every shape survives its request line.
#[test]
fn window_commands_carry_session_and_dir() {
    let (s, w) = (SessionId::random(), WindowId::random());
    let dir = PathBuf::from("/abs/project");
    let rows = [
        (
            WindowCommand::NewWindow {
                session: None,
                dir: None,
                machine: None,
            },
            None,
            None,
        ),
        (
            WindowCommand::NewWindow {
                session: Some(s),
                dir: None,
                machine: None,
            },
            Some(s),
            None,
        ),
        (
            WindowCommand::NewWindow {
                session: None,
                dir: Some(dir.clone()),
                machine: None,
            },
            None,
            Some(dir.as_path()),
        ),
        (
            WindowCommand::NewTab {
                window: Some(w),
                session: Some(s),
                dir: None,
                machine: None,
            },
            Some(s),
            None,
        ),
        (
            WindowCommand::NewTab {
                window: None,
                session: None,
                dir: Some(dir.clone()),
                machine: None,
            },
            None,
            Some(dir.as_path()),
        ),
        (
            WindowCommand::CloseTab {
                tab: TabId::random(),
            },
            None,
            None,
        ),
    ];
    for (command, session, path) in &rows {
        assert_eq!(
            (command.session(), command.dir()),
            (*session, *path),
            "{command:?} must read back its session and dir, as (session(), dir())"
        );
        let line = serde_json::to_string(command).expect("a WindowCommand serializes");
        let back: WindowCommand = serde_json::from_str(&line).unwrap_or_else(|e| {
            panic!("the request line {line} of {command:?} does not parse: {e}")
        });
        assert_eq!(
            &back, command,
            "{command:?} must come back from its request line {line} as it was"
        );
    }
}

/// OC1. An open request naming a machine drains with its path as sent, a `Directory` when it
/// says so and a `File` otherwise, since this machine cannot read that disk; one naming a machine
/// and no path, or an empty machine, is a bad request and is not queued.
#[test]
fn an_open_request_naming_a_machine_keeps_its_path_and_kind() {
    let state = fresh_state();
    let listener = bind(&state);
    let socket = listener.socket_path().to_owned();
    let directory = "/wolf-oc-nowhere/d";
    let file = "/wolf-oc-nowhere/x/a.md";
    let rows = [
        (
            format!(
                "{{\"command\":\"open-file\",\"path\":\"{directory}\",\"machine\":\"m\",\
                 \"directory\":true}}\n"
            ),
            OpenTarget::Directory(PathBuf::from(directory)),
        ),
        (
            format!(
                "{{\"command\":\"open-file\",\"path\":\"{file}\",\"machine\":\"m\",\
                 \"directory\":false}}\n"
            ),
            OpenTarget::File(PathBuf::from(file)),
        ),
    ];
    for (line, expected) in rows {
        assert_taken(&raw_round_trip(&socket, &line), &line);
        let targets: Vec<OpenTarget> = listener
            .drain_requests()
            .iter()
            .map(OpenRequest::target)
            .collect();
        assert_eq!(
            targets,
            vec![expected.clone()],
            "{line:?} must drain as one request whose target is {expected:?}; a File for the \
             directory means its `directory` was not read, and no target that the request was \
             not queued"
        );
    }

    let refused = [
        (
            "a request naming a machine and no path",
            "{\"command\":\"open-file\",\"machine\":\"m\"}\n".to_owned(),
        ),
        (
            "a request naming an empty machine",
            format!("{{\"command\":\"open-file\",\"path\":\"{file}\",\"machine\":\"\"}}\n"),
        ),
    ];
    for (what, line) in refused {
        assert_refused(&raw_round_trip(&socket, &line), what);
        thread::sleep(ABSENCE_SETTLE);
        assert_eq!(
            listener.drain_requests(),
            Vec::new(),
            "{what} must not be queued; a queued request means it was taken anyway."
        );
    }
}

/// OC2. A `new-tab` naming a machine and neither a session nor a dir, or naming an empty machine,
/// is a bad request and is not queued; one naming a machine and an absolute dir is queued, its
/// `machine()` that machine.
#[test]
fn a_new_command_naming_a_machine_names_what_it_attaches() {
    let state = fresh_state();
    let listener = bind(&state);
    listener.take_window_commands();
    let socket = listener.socket_path().to_owned();
    let refused = [
        (
            "a new-tab naming machine m and neither a session nor a dir",
            "{\"command\":\"new-tab\",\"machine\":\"m\"}\n",
        ),
        (
            "a new-tab naming an empty machine and an absolute dir",
            "{\"command\":\"new-tab\",\"machine\":\"\",\"dir\":\"/wolf-oc-nowhere/p\"}\n",
        ),
    ];
    for (what, line) in refused {
        assert_refused(&raw_round_trip(&socket, line), what);
        thread::sleep(ABSENCE_SETTLE);
        let queued = listener.drain_queued();
        assert!(
            queued.is_empty(),
            "{what} must not be queued; the drain holds {queued:?}."
        );
    }

    let line = "{\"command\":\"new-tab\",\"machine\":\"m\",\"dir\":\"/wolf-oc-nowhere/p\"}\n";
    assert_taken(
        &raw_round_trip(&socket, line),
        "a new-tab naming machine m and an absolute dir",
    );
    let taken = match drain_queued(&listener, 1, "the new-tab naming machine m").pop() {
        Some(Queued::Command(taken)) => taken,
        other => panic!("the queue must hold the new-tab command; it holds {other:?}."),
    };
    assert_eq!(
        taken.command.machine(),
        Some("m"),
        "a new-tab naming machine m must drain with machine() Some(\"m\"); None means the field \
         was dropped, so the front-end would open the dir on this machine. It drained as {:?}",
        taken.command
    );
}

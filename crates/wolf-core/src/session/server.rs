//! [`SessionServer`]: a session server endpoint in process. It owns a [`WolfCore`] on a thread of
//! its own and serves it to the clients of the connections it is handed
//! (`specs/sessions.md#the-server-endpoint`).
//!
//! Each connection has a reader thread, which posts what it decodes to the server thread, and,
//! once attached, a writer thread, which drains the client's [`Outbox`] and sends terminal
//! frames. The lock order is the redraw fold, then the published snapshot, then the [`Tap`]'s
//! registry, then an outbox; nothing holds an outbox while it waits on either snapshot lock. A
//! search the server runs for a client takes its sender's lock, then its state's read lock, then
//! the client's outbox ([`searches`](crate::session::searches)).
//!
//! A server given a state directory posts each changed saved tab to a [`SaveWriter`], whose
//! thread writes it, so no SQLite commit runs on the server's thread. A panic while the server's
//! thread handles an event is caught and logged ([`guarded`]), and the server goes on.
//!
//! The core's commands go to the driver alone, the attached client that last attached, sent `drive`
//! or sent input, and the session's sizes and appearance come from it alone
//! (`specs/sessions.md#the-driver`). When the session ends, every attached client is sent
//! `ended`, and a refused `end` answers its sender alone.
//!
//! A connection whose hello names another protocol version attaches nothing, and is answered
//! `end`, `describe` and `open`, which the `wolf` command sends through
//! [`Unattached`](crate::session::Unattached) (`specs/sessions.md#unattached-connections`).

use std::collections::{HashMap, VecDeque};
use std::io::Write as _;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use rmpv::Value;

use crate::api::{CoreConfig, CoreError, UnsavedAnswer, WolfCore};
use crate::ids::SessionId;
use crate::open_channel::{self, OpenWait};
use crate::redraw::{catch_up, RedrawFold};
use crate::render::{SharedSnapshot, Snapshot};
use crate::search::SearchOptions;
use crate::session::protocol::{
    asset_value, digest, editor_message, Attach, Call, ClientInfo, ClientMessage, DriverRole,
    EditorRecord, EndReply, FrameDelta, HelloReply, Published, RecordedEvent, ServerMessage,
    SessionState,
};
use crate::session::registry;
use crate::session::searches::ServedSearch;
use crate::session::store::{SaveWriter, SessionStore};
use crate::session::wire::{self, to_value};
use crate::session::{ServerOptions, SessionError};
use crate::shared::{TrackedCwd, WakeFn};
use crate::terminal::{TerminalFrame, TerminalId, TerminalRegistry};

/// The name of a server's own thread.
const SERVER_THREAD_NAME: &str = "wolf-session";
/// The name of a connection's reader thread.
const READER_THREAD_NAME: &str = "wolf-sess-read";
/// The name of a connection's writer thread.
const WRITER_THREAD_NAME: &str = "wolf-sess-write";

/// How long a server whose session ended waits for its writers to send what is queued before it
/// shuts down the connections still writing: well inside the tests' `FLUSH_TIMEOUT`.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// How often a server whose session ended looks whether its writers are done.
const CLOSE_POLL: Duration = Duration::from_millis(10);

/// A session server endpoint in process: it owns a [`WolfCore`] on a thread of its own and serves
/// it to every client of a connection made by [`connect`](Self::connect).
///
/// Dropping a server whose session runs ends the session as dropping its `WolfCore` would, then
/// joins its thread.
pub struct SessionServer {
    /// Posts to the server's thread.
    events: Sender<ServerEvent>,
    /// The server's thread, until joined.
    thread: Option<JoinHandle<()>>,
    /// What the connections' threads share with it.
    shared: Arc<Shared>,
}

impl SessionServer {
    /// Starts a server whose thread starts a [`WolfCore`] with `cfg`, and returns once the core
    /// has started.
    ///
    /// # Errors
    ///
    /// The core's start error, or [`CoreError::Runtime`] when the thread cannot be spawned.
    pub fn start(cfg: CoreConfig, opts: ServerOptions) -> Result<Self, CoreError> {
        let (events, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let posted = events.clone();
        let thread = std::thread::Builder::new()
            .name(SERVER_THREAD_NAME.to_owned())
            .spawn(move || serve(cfg, opts, posted, rx, ready_tx))
            .map_err(CoreError::Runtime)?;
        match ready_rx.recv() {
            Ok(Ok(shared)) => Ok(Self {
                events,
                thread: Some(thread),
                shared,
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err(CoreError::Session(SessionError::Closed))
            }
        }
    }

    /// A new connection to the server, whose other end the server serves.
    ///
    /// # Errors
    ///
    /// When the socket pair cannot be made, or the session has ended.
    pub fn connect(&self) -> std::io::Result<UnixStream> {
        let (ours, theirs) = UnixStream::pair()?;
        self.events
            .send(ServerEvent::Connect(theirs))
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::NotConnected, "session ended"))?;
        Ok(ours)
    }

    /// The fold state and the published snapshot, taken as an attach takes them, for a check
    /// that a client's replica holds the same.
    #[must_use]
    pub fn states(&self) -> (Snapshot, Snapshot) {
        let (fold, published, _) = self.shared.take_states(|| {});
        (fold, published)
    }

    /// The session's ID.
    #[must_use]
    pub fn session(&self) -> SessionId {
        self.shared.session
    }

    /// The number of searches the server runs for its clients, for a test that a search a
    /// client ended, or a closed connection's, ends on the server.
    #[must_use]
    pub fn served_searches(&self) -> usize {
        self.shared.served.load(Ordering::SeqCst)
    }

    /// Gives each terminal the server's core starts after the call `id` as its `WOLF_SESSION_ID`,
    /// in place of the session's own: a client that owns the server gives it the session its tab
    /// is saved under (`specs/sessions.md#the-client`).
    pub(crate) fn set_terminal_session(&self, id: SessionId) {
        self.shared.terminals.set_session_id(id);
    }

    /// The ID the terminals of the server's core carry: the session's own until
    /// [`set_terminal_session`](Self::set_terminal_session) gives another.
    pub(crate) fn terminal_session(&self) -> Option<SessionId> {
        self.shared.terminals.session_id()
    }

    /// Waits until the session ends, and returns whether the server's thread ended without a
    /// panic escaping it.
    pub fn join(mut self) -> bool {
        self.thread
            .take()
            .is_none_or(|thread| thread.join().is_ok())
    }

    /// A handle that hands the server connections from another thread.
    pub(crate) fn connector(&self) -> Connector {
        Connector {
            events: self.events.clone(),
        }
    }
}

/// Hands a [`SessionServer`] connections from another thread, as a session daemon's accept
/// thread does.
pub(crate) struct Connector {
    /// Posts to the server's thread.
    events: Sender<ServerEvent>,
}

impl Connector {
    /// Hands the server `stream`, a connection whose other end is a client's. `false` once the
    /// session has ended.
    pub(crate) fn hand(&self, stream: UnixStream) -> bool {
        self.events.send(ServerEvent::Connect(stream)).is_ok()
    }
}

impl Drop for SessionServer {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = self.events.send(ServerEvent::Stop);
            let _ = thread.join();
        }
    }
}

/// What a server's thread is posted.
enum ServerEvent {
    /// The core's wake fired.
    Wake,
    /// A new connection, the server's end.
    Connect(UnixStream),
    /// A message a connection's reader decoded.
    Message(u64, Box<ClientMessage>),
    /// A connection ended.
    Closed(u64),
    /// The [`SessionServer`] was dropped.
    Stop,
}

/// What a server's connection threads, and its [`SessionServer`], share with its thread.
struct Shared {
    /// The session's ID.
    session: SessionId,
    /// The core's configured working directory, canonical.
    dir: String,
    /// The redraw handler's fold.
    fold: Arc<tokio::sync::Mutex<RedrawFold>>,
    /// The published snapshot.
    snapshot: SharedSnapshot,
    /// Neovim's tracked working directory.
    tracked_cwd: TrackedCwd,
    /// The terminal sessions, whose frames the writers send.
    terminals: Arc<TerminalRegistry>,
    /// The tap the redraw handler and the snapshot hand their records to.
    tap: Arc<Tap>,
    /// The session state last sent to the clients, which a resync carries.
    state: Mutex<SessionState>,
    /// The number of live searches the server runs for its clients.
    served: Arc<AtomicUsize>,
}

impl Shared {
    /// Takes the fold state, the published snapshot and the tracked working directory as an
    /// attach or a resync takes them, and runs `register` while both are held.
    ///
    /// Under the fold lock it first brings the fold up to date, as the next notification would,
    /// and hands what that took to every attached client as a record of no event. Then, under the
    /// published snapshot's read guard, it clones both and runs `register`.
    fn take_states(&self, register: impl FnOnce()) -> (Snapshot, Snapshot, Option<PathBuf>) {
        let mut fold = self.fold.blocking_lock();
        let (reset_before, dismissal_before) = catch_up(&self.snapshot, &mut fold);
        if reset_before || dismissal_before.is_some() {
            self.tap.record(EditorRecord {
                event: RecordedEvent::Redraw(Vec::new()),
                reset_before,
                dismissal_before,
                dismissal_at_publish: None,
            });
        }
        let published = self.snapshot.read();
        let states = (
            fold.state().clone(),
            published.clone(),
            self.tracked_cwd.read().clone(),
        );
        register();
        drop(published);
        drop(fold);
        states
    }

    /// The `attach` or `resync` message of what [`take_states`](Self::take_states) took, with
    /// the session state last sent.
    fn attach(&self, (fold, published, cwd): (Snapshot, Snapshot, Option<PathBuf>)) -> Attach {
        let (cols, rows) = self.snapshot.size();
        Attach {
            fold,
            published,
            cols,
            rows,
            cwd,
            state: self.state.lock().clone(),
        }
    }

    /// Queues a `digest` of the fold state and the published snapshot for every attached client,
    /// under the fold lock and the read guard, as an editor record is queued, so it hashes the
    /// point of the stream it takes. It brings the fold up to date with nothing.
    fn send_digest(&self) {
        if !self.tap.attached() {
            return;
        }
        let fold = self.fold.blocking_lock();
        let published = self.snapshot.read();
        match encode(&ServerMessage::Digest(digest(fold.state(), &published))) {
            Ok(bytes) => self.tap.queue(&Arc::new(bytes)),
            Err(e) => tracing::warn!("a digest did not encode: {e}"),
        }
        drop(published);
        drop(fold);
    }
}

/// The registry of attached clients' outboxes, which every editor record and published change
/// reaches while a client is attached.
pub(crate) struct Tap {
    /// Whether any client is attached, read without the lock.
    attached: AtomicBool,
    /// The attached clients' outboxes.
    outboxes: Mutex<Vec<Arc<Outbox>>>,
}

impl Tap {
    /// A tap with no client attached.
    fn new() -> Self {
        Self {
            attached: AtomicBool::new(false),
            outboxes: Mutex::new(Vec::new()),
        }
    }

    /// Whether any client is attached.
    pub(crate) fn attached(&self) -> bool {
        self.attached.load(Ordering::SeqCst)
    }

    /// Encodes `record` once and queues it for every attached client.
    pub(crate) fn record(&self, record: EditorRecord) {
        if !self.attached() {
            return;
        }
        match editor_message(record).and_then(|value| Ok(wire::frame_bytes(&value)?)) {
            Ok(bytes) => self.queue(&Arc::new(bytes)),
            Err(e) => tracing::warn!("an editor record did not encode: {e}"),
        }
    }

    /// Encodes `change` once and queues it for every attached client.
    pub(crate) fn published(&self, change: Published) {
        if !self.attached() {
            return;
        }
        match encode(&ServerMessage::Published(change)) {
            Ok(bytes) => self.queue(&Arc::new(bytes)),
            Err(e) => tracing::warn!("a published change did not encode: {e}"),
        }
    }

    /// Queues `bytes` as an editor record or a published change for every attached client.
    fn queue(&self, bytes: &Arc<Vec<u8>>) {
        for outbox in self.outboxes.lock().iter() {
            outbox.push_stream(bytes);
        }
    }

    /// Attaches `outbox`.
    fn register(&self, outbox: Arc<Outbox>) {
        let mut outboxes = self.outboxes.lock();
        outboxes.push(outbox);
        self.attached.store(true, Ordering::SeqCst);
    }

    /// Detaches `outbox`.
    fn unregister(&self, outbox: &Arc<Outbox>) {
        let mut outboxes = self.outboxes.lock();
        outboxes.retain(|o| !Arc::ptr_eq(o, outbox));
        self.attached.store(!outboxes.is_empty(), Ordering::SeqCst);
    }

    /// Runs `f` on every attached client's outbox.
    fn each(&self, f: impl Fn(&Arc<Outbox>)) {
        for outbox in self.outboxes.lock().iter() {
            f(outbox);
        }
    }
}

/// One attached client's queue: the frames its writer sends, in order.
struct Outbox {
    /// The queue.
    state: Mutex<OutboxState>,
    /// Signalled on each change.
    ready: Condvar,
    /// The bytes of editor records and published changes past which the client is resynced.
    backlog: usize,
}

/// An [`Outbox`]'s queue.
#[derive(Default)]
struct OutboxState {
    /// The answer to the client's hello and its `attach`, sent ahead of everything else, a
    /// resync included.
    head: Vec<Arc<Vec<u8>>>,
    /// The frames to send, in order.
    items: VecDeque<Item>,
    /// The bytes of the editor records and published changes in `items`.
    stream_bytes: usize,
    /// The client passed the backlog or asked a resync: its records were dropped and no new one
    /// is queued until a resync.
    marked: bool,
    /// A terminal frame may be newer than the one the client was sent.
    frames_changed: bool,
    /// The connection is to close once `items` is sent.
    closed: bool,
}

/// One entry of an [`Outbox`].
enum Item {
    /// An editor record or a published change, which a resync replaces.
    Stream(Arc<Vec<u8>>),
    /// Anything else, which keeps its place.
    Other(Arc<Vec<u8>>),
    /// The terminal frames newer than those sent, sent at this place, ahead of a reply.
    Frames,
}

/// What a writer sends next.
enum Outgoing {
    /// A message's frame.
    Bytes(Arc<Vec<u8>>),
    /// The terminal frames newer than those sent.
    Frames,
}

/// What a writer takes from its [`Outbox`] on each pass.
struct Batch {
    /// What to send, in order.
    items: Vec<Outgoing>,
    /// Whether the client is to be resynced first.
    resync: bool,
    /// Whether to send the terminal frames after.
    frames: bool,
    /// Whether to close the connection after.
    closed: bool,
}

impl Outbox {
    /// An empty outbox resyncing past `backlog` bytes.
    fn new(backlog: usize) -> Self {
        Self {
            state: Mutex::new(OutboxState::default()),
            ready: Condvar::new(),
            backlog,
        }
    }

    /// Queues an editor record or a published change, unless the client is marked; past the
    /// backlog it drops every one queued and marks the client.
    fn push_stream(&self, bytes: &Arc<Vec<u8>>) {
        let mut state = self.state.lock();
        if state.closed || state.marked {
            return;
        }
        state.stream_bytes += bytes.len();
        state.items.push_back(Item::Stream(bytes.clone()));
        if state.stream_bytes > self.backlog {
            state.items.retain(|item| !matches!(item, Item::Stream(_)));
            state.stream_bytes = 0;
            state.marked = true;
        }
        self.ready.notify_one();
    }

    /// Queues any other frame.
    fn push_other(&self, bytes: Vec<u8>) {
        let mut state = self.state.lock();
        if state.closed {
            return;
        }
        state.items.push_back(Item::Other(Arc::new(bytes)));
        self.ready.notify_one();
    }

    /// Queues `reply` behind the terminal frames newer than those sent, so a request that
    /// published a frame is answered once the client holds it.
    fn push_reply(&self, reply: Vec<u8>) {
        let mut state = self.state.lock();
        if state.closed {
            return;
        }
        state.items.push_back(Item::Frames);
        state.items.push_back(Item::Other(Arc::new(reply)));
        self.ready.notify_one();
    }

    /// Queues `bytes` ahead of everything else, a resync included, behind what is already
    /// there, before the writer starts.
    fn push_head(&self, bytes: Vec<u8>) {
        self.state.lock().head.push(Arc::new(bytes));
    }

    /// Marks the terminal frames changed.
    fn frames_changed(&self) {
        let mut state = self.state.lock();
        state.frames_changed = true;
        self.ready.notify_one();
    }

    /// Closes the connection once what is queued is sent.
    fn close(&self) {
        let mut state = self.state.lock();
        state.closed = true;
        self.ready.notify_one();
    }

    /// Whether the connection is closing.
    fn is_closed(&self) -> bool {
        self.state.lock().closed
    }

    /// Drops every record queued and marks the client, as passing the backlog does, so its
    /// writer sends a resync next: for a client that asked one.
    fn mark(&self) {
        let mut state = self.state.lock();
        if state.closed {
            return;
        }
        state.items.retain(|item| !matches!(item, Item::Stream(_)));
        state.stream_bytes = 0;
        state.marked = true;
        self.ready.notify_one();
    }

    /// Clears the mark and drops any record queued, for a resync taken now.
    fn resynced(&self) {
        let mut state = self.state.lock();
        state.items.retain(|item| !matches!(item, Item::Stream(_)));
        state.stream_bytes = 0;
        state.marked = false;
    }

    /// Blocks until there is something to do, and takes it.
    fn take(&self) -> Batch {
        let mut state = self.state.lock();
        while state.head.is_empty()
            && state.items.is_empty()
            && !state.marked
            && !state.frames_changed
            && !state.closed
        {
            self.ready.wait(&mut state);
        }
        let mut head: Vec<Outgoing> = state.head.drain(..).map(Outgoing::Bytes).collect();
        if state.marked {
            return Batch {
                items: head,
                resync: true,
                frames: false,
                closed: false,
            };
        }
        head.extend(state.items.drain(..).map(|item| match item {
            Item::Stream(bytes) | Item::Other(bytes) => Outgoing::Bytes(bytes),
            Item::Frames => Outgoing::Frames,
        }));
        let items = head;
        state.stream_bytes = 0;
        Batch {
            items,
            resync: false,
            frames: std::mem::take(&mut state.frames_changed),
            closed: state.closed,
        }
    }
}

/// `message` as the bytes of one frame.
fn encode(message: &ServerMessage) -> Result<Vec<u8>, SessionError> {
    Ok(wire::frame_bytes(&message.encode()?)?)
}

/// The server's thread: starts the core, reports the start, and serves until the session ends.
fn serve(
    cfg: CoreConfig,
    opts: ServerOptions,
    events: Sender<ServerEvent>,
    rx: Receiver<ServerEvent>,
    ready: Sender<Result<Arc<Shared>, CoreError>>,
) {
    let woke = Arc::new(AtomicBool::new(false));
    let wake: WakeFn = {
        let events = events.clone();
        let woke = woke.clone();
        Arc::new(move || {
            if !woke.swap(true, Ordering::SeqCst) {
                let _ = events.send(ServerEvent::Wake);
            }
        })
    };
    let dir = std::fs::canonicalize(&cfg.cwd)
        .unwrap_or_else(|_| cfg.cwd.clone())
        .to_string_lossy()
        .into_owned();
    let core = match WolfCore::start(cfg, wake) {
        Ok(core) => core,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    core.set_session_id(opts.session);
    let saver = opts
        .state
        .as_deref()
        .and_then(|state| SaveWriter::start(SessionStore::open(state), opts.session, dir.clone()));
    restore_saved(&core, saver.as_ref());
    let digest_every = opts.digest;
    let tap = Arc::new(Tap::new());
    let snapshot = core.snapshot_handle();
    snapshot.set_tap(tap.clone());
    let shared = Arc::new(Shared {
        session: opts.session,
        dir,
        fold: core.fold(),
        snapshot,
        tracked_cwd: core.tracked_cwd_cell(),
        terminals: core.terminal_registry(),
        tap,
        state: Mutex::new(SessionState::default()),
        served: Arc::new(AtomicUsize::new(0)),
    });
    let mut server = Server {
        core: Some(core),
        shared: shared.clone(),
        backlog: opts.backlog,
        events,
        woke,
        conns: HashMap::new(),
        next_conn: 0,
        saver,
        socket: opts.socket,
        panic_on: opts.panic_on,
        protocol: opts.protocol,
        search_frame: opts
            .search_frame
            .min(usize::try_from(wire::MAX_FRAME).unwrap_or(usize::MAX)),
        writers: Vec::new(),
        driver: None,
        claims: 0,
    };
    *shared.state.lock() = server.session_state();
    if ready.send(Ok(shared)).is_err() {
        return;
    }
    let mut digest_due = digest_every.map(|every| Instant::now() + every);
    while let Some(event) = next_event(&rx, digest_due) {
        if let (Some(every), Some(due)) = (digest_every, digest_due) {
            if Instant::now() >= due {
                if server.core.is_some() {
                    guarded("a digest", || server.shared.send_digest());
                }
                digest_due = Some(Instant::now() + every);
            }
        }
        let Some(event) = event else {
            continue;
        };
        let go_on = guarded("a session event", || server.handle(event)).unwrap_or(true);
        if server.core.is_some() {
            guarded("the session state", || server.send_state());
        }
        if !go_on {
            break;
        }
    }
    server.close_all();
    server.join_writers();
}

/// The server thread's next event, waiting no later than `due` when it is given: `Some(None)`
/// once `due` has passed, and `None` once every sender has gone.
fn next_event(rx: &Receiver<ServerEvent>, due: Option<Instant>) -> Option<Option<ServerEvent>> {
    let Some(due) = due else {
        return rx.recv().ok().map(Some);
    };
    match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
        Ok(event) => Some(Some(event)),
        Err(RecvTimeoutError::Timeout) => Some(None),
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

/// Runs `f`, and catches and logs a panic in it as the handling of `what`. `None` when it
/// panicked.
fn guarded<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    match caught {
        Ok(value) => Some(value),
        Err(panic) => {
            let message = panic
                .downcast_ref::<&str>()
                .map(|m| (*m).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            tracing::error!("the session server panicked handling {what}: {message}");
            None
        }
    }
}

/// Restores the tab `saver`'s session saved, when it has a row, as a front-end restores a saved
/// tab.
fn restore_saved(core: &WolfCore, saver: Option<&SaveWriter>) {
    let Some(saved) = saver.and_then(|saver| saver.store().read(saver.session())) else {
        return;
    };
    core.set_sidebar(saved.tab.content.sidebar.clone());
    core.seed_tab(saved.tab.clone());
    core.restore_panes(&saved.tab.content);
}

/// Sets `socket`'s modification time to now, when the server has one.
fn touch_socket(socket: Option<&Path>) {
    if let Some(socket) = socket {
        registry::touch(socket);
    }
}

/// The error a refused `:qa` echoes in Neovim for the running `programs`.
fn running_programs_refusal(programs: &[String]) -> String {
    format!(
        "{}: still running in a terminal; :qa! ends the session",
        programs.join(", ")
    )
}

/// The leading identifier of `call`'s `Debug` form: its variant's name.
fn call_name(call: &Call) -> String {
    format!("{call:?}")
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect()
}

/// A connection the server serves.
struct Conn {
    /// The server's end, for its writer.
    stream: UnixStream,
    /// Where it stands.
    state: ConnState,
}

/// Where a connection stands.
enum ConnState {
    /// No hello yet.
    New,
    /// A hello of another protocol version: only `end` is answered.
    Mismatched,
    /// Attached: its writer drains `outbox`.
    Attached {
        /// The client's queue.
        outbox: Arc<Outbox>,
        /// The client, as its hello named it.
        info: ClientInfo,
        /// The number of its last claim of the driver, by attaching, by `drive` or by input.
        claim: u64,
        /// The searches it started, by its ID for each.
        searches: HashMap<u64, Arc<ServedSearch>>,
        /// Its last `set_terminal_shown` of each terminal.
        shown: HashMap<TerminalId, bool>,
    },
}

/// A [`ConnState`] without its fields.
#[derive(Clone, Copy)]
enum Stage {
    /// [`ConnState::New`].
    New,
    /// [`ConnState::Mismatched`].
    Mismatched,
    /// [`ConnState::Attached`].
    Attached,
}

impl Stage {
    /// The stage of `state`.
    fn of(state: &ConnState) -> Self {
        match state {
            ConnState::New => Self::New,
            ConnState::Mismatched => Self::Mismatched,
            ConnState::Attached { .. } => Self::Attached,
        }
    }
}

/// The server's thread's state.
struct Server {
    /// The core, until the session ends.
    core: Option<WolfCore>,
    /// What the connection threads share.
    shared: Arc<Shared>,
    /// The backlog bound of each outbox.
    backlog: usize,
    /// Posts to this thread.
    events: Sender<ServerEvent>,
    /// Set by the core's wake until this thread takes it.
    woke: Arc<AtomicBool>,
    /// The connections, by id.
    conns: HashMap<u64, Conn>,
    /// The next connection's id.
    next_conn: u64,
    /// The writer of the session's saved state, until the session ends.
    saver: Option<SaveWriter>,
    /// The socket whose modification time each attach sets.
    socket: Option<PathBuf>,
    /// The call whose handling panics, a test's seam.
    panic_on: Option<String>,
    /// The protocol version the server speaks, a test's seam.
    protocol: u32,
    /// The bound of a `file_search` frame's body, `ServerOptions::search_frame` clamped to
    /// `wire::MAX_FRAME`.
    search_frame: usize,
    /// The connections' writer threads, each with its stream, pruned as they end.
    writers: Vec<(JoinHandle<()>, UnixStream)>,
    /// The attached connection that drives, `None` while none is attached.
    driver: Option<u64>,
    /// The number of the last claim of the driver.
    claims: u64,
}

impl Server {
    /// Handles one event; `false` once the session has ended.
    fn handle(&mut self, event: ServerEvent) -> bool {
        match event {
            ServerEvent::Wake => {
                self.woke.store(false, Ordering::SeqCst);
                self.on_wake()
            }
            ServerEvent::Connect(stream) => {
                self.connect(stream);
                true
            }
            ServerEvent::Message(id, message) => self.message(id, *message),
            ServerEvent::Closed(id) => {
                self.drop_conn(id);
                true
            }
            ServerEvent::Stop => false,
        }
    }

    /// The core's wake: takes an end its Neovim asked for, else advances the pane model, sends
    /// the driver the commands, and marks the terminal frames changed for every writer. `false`
    /// once the session has ended.
    fn on_wake(&mut self) -> bool {
        let Some(core) = &self.core else {
            return true;
        };
        let end_request = core.take_end_request();
        if let Some(force) = end_request {
            return self.end_from_neovim(force);
        }
        core.sync_panes();
        let commands = core.drain_commands();
        if !commands.is_empty() {
            self.send_to_driver(&ServerMessage::Commands(commands));
        }
        self.send_state();
        self.shared.tap.each(|outbox| outbox.frames_changed());
        true
    }

    /// Ends the session as an `end` with `force` does, for the `:qa` family in its Neovim
    /// (`specs/sessions.md#ending-from-neovim`): an end reaches every client, and a refusal for
    /// running programs is echoed in Neovim. `false` once the session has ended.
    fn end_from_neovim(&mut self, force: bool) -> bool {
        let reply = self.end(force);
        if reply.ended {
            self.announce_end(None);
            return false;
        }
        if !reply.programs.is_empty() {
            if let Some(core) = &self.core {
                core.echo_error(&running_programs_refusal(&reply.programs));
            }
        }
        true
    }

    /// Queues `ended`, with `ended` true, for every attached client but `except`.
    fn announce_end(&self, except: Option<u64>) {
        let bytes = match encode(&ServerMessage::Ended(EndReply {
            ended: true,
            ..EndReply::default()
        })) {
            Ok(bytes) => bytes,
            Err(e) => return tracing::warn!("a session's end did not encode: {e}"),
        };
        for (id, conn) in &self.conns {
            if let ConnState::Attached { outbox, .. } = &conn.state {
                if Some(*id) != except {
                    outbox.push_other(bytes.clone());
                }
            }
        }
    }

    /// Makes connection `id` the driver: sends `driver` false to the previous one and true to
    /// `id`. Returns `true`, the session going on.
    fn claim(&mut self, id: u64) -> bool {
        self.claims += 1;
        let claims = self.claims;
        if let Some(ConnState::Attached { claim, .. }) =
            self.conns.get_mut(&id).map(|conn| &mut conn.state)
        {
            *claim = claims;
        } else {
            return true;
        }
        if let Some(previous) = self.driver.replace(id).filter(|previous| *previous != id) {
            self.send_to(previous, &ServerMessage::Driver(false));
        }
        self.send_to(id, &ServerMessage::Driver(true));
        true
    }

    /// Whether to apply `call` from connection `id`: from a connection that is not the driver,
    /// input first makes it the driver, and a size, the appearance or a page's view is dropped
    /// (`specs/sessions.md#the-driver`).
    fn admit(&mut self, id: u64, call: &Call) -> bool {
        if self.driver == Some(id) {
            return true;
        }
        match call.driver_role() {
            DriverRole::Input => self.claim(id),
            DriverRole::DriverOnly => false,
            DriverRole::Other => true,
        }
    }

    /// When connection `id`, gone, was the driver, makes the remaining attached connection that
    /// claimed it last the driver and tells it.
    fn hand_over(&mut self, id: u64) {
        if self.driver != Some(id) {
            return;
        }
        self.driver = self
            .conns
            .iter()
            .filter_map(|(id, conn)| match &conn.state {
                ConnState::Attached { claim, .. } => Some((*claim, *id)),
                _ => None,
            })
            .max()
            .map(|(_, id)| id);
        if let Some(driver) = self.driver {
            self.send_to(driver, &ServerMessage::Driver(true));
        }
    }

    /// Queues `message` for attached connection `id`, in order with what is queued.
    fn send_to(&self, id: u64, message: &ServerMessage) {
        let Some(ConnState::Attached { outbox, .. }) = self.conns.get(&id).map(|c| &c.state) else {
            return;
        };
        match encode(message) {
            Ok(bytes) => outbox.push_other(bytes),
            Err(e) => tracing::warn!("a session message did not encode: {e}"),
        }
    }

    /// Queues `message` for the driver, or for every attached client when none drives.
    fn send_to_driver(&self, message: &ServerMessage) {
        match self.driver {
            Some(driver) => self.send_to(driver, message),
            None => self.broadcast(message),
        }
    }

    /// Sends every attached client the session state when it differs from the last sent.
    fn send_state(&self) {
        let state = self.session_state();
        {
            let mut last = self.shared.state.lock();
            if *last == state {
                return;
            }
            *last = state.clone();
        }
        self.save(&state);
        self.broadcast(&ServerMessage::State(Box::new(state)));
    }

    /// Posts `state`'s saved tab to the saved-state writer, when the server keeps one.
    fn save(&self, state: &SessionState) {
        if let (Some(saver), Some(tab)) = (&self.saver, &state.saved_tab) {
            saver.post(tab.clone());
        }
    }

    /// The session state as the core holds it.
    fn session_state(&self) -> SessionState {
        let Some(core) = &self.core else {
            return self.shared.state.lock().clone();
        };
        SessionState {
            liveness: core.liveness(),
            restart_generation: core.restart_generation(),
            pane_layout: (*core.pane_layout()).clone(),
            drawer_terminal: core.drawer_terminal(),
            live_terminals: core.live_terminals(),
            terminal_names: core.terminal_names(),
            nav_history: core.nav_history_copy(),
            saved_tab: core.saved_tab(),
        }
    }

    /// Queues `message` for every attached client.
    fn broadcast(&self, message: &ServerMessage) {
        match encode(message) {
            Ok(bytes) => self
                .shared
                .tap
                .each(|outbox| outbox.push_other(bytes.clone())),
            Err(e) => tracing::warn!("a session message did not encode: {e}"),
        }
    }

    /// Takes a new connection and starts its reader.
    fn connect(&mut self, stream: UnixStream) {
        let id = self.next_conn;
        self.next_conn += 1;
        let reader = match stream.try_clone() {
            Ok(reader) => reader,
            Err(e) => {
                tracing::warn!("a session connection could not be read: {e}");
                return;
            }
        };
        let events = self.events.clone();
        let spawned = std::thread::Builder::new()
            .name(READER_THREAD_NAME.to_owned())
            .spawn(move || read_conn(id, reader, &events));
        if let Err(e) = spawned {
            tracing::warn!("a session connection's reader did not start: {e}");
            return;
        }
        self.conns.insert(
            id,
            Conn {
                stream,
                state: ConnState::New,
            },
        );
    }

    /// Handles `message` from connection `id`; `false` once the session has ended.
    fn message(&mut self, id: u64, message: ClientMessage) -> bool {
        let Some(stage) = self.conns.get(&id).map(|conn| Stage::of(&conn.state)) else {
            return true;
        };
        match (message, stage) {
            (ClientMessage::Hello(hello), Stage::New) => {
                let reply = self.hello_reply();
                if hello.protocol == self.protocol {
                    let info = ClientInfo {
                        machine: hello.machine,
                        tab: hello.tab,
                    };
                    self.attach(id, info, &reply);
                } else {
                    self.write_direct(id, &ServerMessage::Hello(reply));
                    if let Some(conn) = self.conns.get_mut(&id) {
                        conn.state = ConnState::Mismatched;
                    }
                }
                true
            }
            (ClientMessage::End(end), Stage::Mismatched | Stage::Attached) => {
                let reply = self.end(end.force);
                let ended = reply.ended;
                self.reply_to(id, &ServerMessage::Ended(reply));
                if ended {
                    self.announce_end(Some(id));
                }
                !ended
            }
            (ClientMessage::Describe, Stage::Mismatched) => {
                self.describe(id);
                true
            }
            (ClientMessage::Open { path, wait }, Stage::Mismatched) => {
                self.open(id, path, wait);
                true
            }
            (ClientMessage::Op(call), Stage::Attached) => {
                if matches!(call, Call::Kill) {
                    return self.kill();
                }
                if !self.admit(id, &call) {
                    return true;
                }
                if let Some(Err(e)) = guarded("an operation", || self.call(id, call)) {
                    tracing::warn!("a session operation failed: {e}");
                }
                true
            }
            (ClientMessage::Drive, Stage::Attached) => self.claim(id),
            (ClientMessage::Resync, Stage::Attached) => {
                if let Some(ConnState::Attached { outbox, .. }) =
                    self.conns.get(&id).map(|conn| &conn.state)
                {
                    outbox.mark();
                }
                true
            }
            (ClientMessage::EndSearch { search }, Stage::Attached) => {
                if let Some(ConnState::Attached { searches, .. }) =
                    self.conns.get_mut(&id).map(|conn| &mut conn.state)
                {
                    searches.remove(&search);
                }
                true
            }
            (ClientMessage::Request { id: request, call }, Stage::Attached) => {
                if matches!(call, Call::Kill) {
                    self.reply_to(
                        id,
                        &ServerMessage::Reply {
                            id: request,
                            value: Value::Nil,
                        },
                    );
                    return self.kill();
                }
                if !self.admit(id, &call) {
                    self.reply_to(
                        id,
                        &ServerMessage::Reply {
                            id: request,
                            value: Value::Nil,
                        },
                    );
                    return true;
                }
                let value = guarded("a request", || self.call(id, call))
                    .unwrap_or(Ok(Value::Nil))
                    .unwrap_or_else(|e| {
                        tracing::warn!("a session request failed: {e}");
                        Value::Nil
                    });
                self.send_state();
                self.reply_to(id, &ServerMessage::Reply { id: request, value });
                true
            }
            _ => {
                if let Some(conn) = self.conns.remove(&id) {
                    let _ = conn.stream.shutdown(Shutdown::Both);
                }
                true
            }
        }
    }

    /// The answer to a hello.
    fn hello_reply(&self) -> HelloReply {
        let clients = self
            .conns
            .values()
            .filter_map(|conn| match &conn.state {
                ConnState::Attached { info, .. } => Some(info.clone()),
                _ => None,
            })
            .collect();
        HelloReply {
            clients,
            dir: self.shared.dir.clone(),
            programs: self.running_programs(),
            protocol: self.protocol,
            session: self.shared.session,
        }
    }

    /// The program each terminal runs in its foreground other than its shell, as
    /// [`WolfCore::running_programs`] names it.
    fn running_programs(&self) -> Vec<String> {
        self.core
            .as_ref()
            .map_or_else(Vec::new, WolfCore::running_programs)
    }

    /// Attaches connection `id`: registers its outbox, then queues the answer to its hello and
    /// its `attach` ahead of every record tapped since and of any resync, starts its writer, and
    /// touches the server's socket.
    fn attach(&mut self, id: u64, info: ClientInfo, reply: &HelloReply) {
        let Some(conn) = self.conns.get(&id) else {
            return;
        };
        let writer = match conn.stream.try_clone() {
            Ok(writer) => writer,
            Err(e) => {
                tracing::warn!("a session connection could not be written: {e}");
                return;
            }
        };
        self.send_state();
        let outbox = Arc::new(Outbox::new(self.backlog));
        let registered = outbox.clone();
        let states = self
            .shared
            .take_states(|| self.shared.tap.register(registered));
        let attach = self.shared.attach(states);
        let encoded = encode(&ServerMessage::Attach(Box::new(attach)))
            .and_then(|attach| Ok((attach, encode(&ServerMessage::Hello(reply.clone()))?)));
        let (attach, hello) = match encoded {
            Ok(frames) => frames,
            Err(e) => {
                tracing::warn!("an attach did not encode: {e}");
                self.shared.tap.unregister(&outbox);
                return;
            }
        };
        outbox.push_head(hello);
        outbox.push_head(attach);
        outbox.frames_changed();
        let shutdown = match writer.try_clone() {
            Ok(shutdown) => shutdown,
            Err(e) => {
                tracing::warn!("a session connection could not be written: {e}");
                self.shared.tap.unregister(&outbox);
                return;
            }
        };
        let shared = self.shared.clone();
        let written = outbox.clone();
        let spawned = std::thread::Builder::new()
            .name(WRITER_THREAD_NAME.to_owned())
            .spawn(move || write_conn(writer, &written, &shared));
        let thread = match spawned {
            Ok(thread) => thread,
            Err(e) => {
                tracing::warn!("a session connection's writer did not start: {e}");
                self.shared.tap.unregister(&outbox);
                return;
            }
        };
        self.writers.retain(|(thread, _)| !thread.is_finished());
        self.writers.push((thread, shutdown));
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.state = ConnState::Attached {
                outbox,
                info,
                claim: 0,
                searches: HashMap::new(),
                shown: HashMap::new(),
            };
        }
        touch_socket(self.socket.as_deref());
        self.claim(id);
    }

    /// Writes `message` to connection `id` from this thread, for a connection with no writer.
    fn write_direct(&mut self, id: u64, message: &ServerMessage) {
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        let written = encode(message).and_then(|bytes| Ok(conn.stream.write_all(&bytes)?));
        if let Err(e) = written {
            tracing::warn!("a session message could not be written: {e}");
        }
    }

    /// Sends `message` to connection `id`: through its outbox, behind the terminal frames newer
    /// than those sent, when attached, else directly.
    fn reply_to(&mut self, id: u64, message: &ServerMessage) {
        let outbox = match self.conns.get(&id).map(|conn| &conn.state) {
            Some(ConnState::Attached { outbox, .. }) => outbox.clone(),
            Some(_) => return self.write_direct(id, message),
            None => return,
        };
        match encode(message) {
            Ok(bytes) => outbox.push_reply(bytes),
            Err(e) => tracing::warn!("a session reply did not encode: {e}"),
        }
    }

    /// Detaches connection `id`, ending its searches, shows each terminal it spoke of as the
    /// remaining connections do, and hands the driver over when it drove.
    fn drop_conn(&mut self, id: u64) {
        match self.conns.remove(&id).map(|conn| (conn.state, conn.stream)) {
            Some((
                ConnState::Attached {
                    outbox,
                    searches,
                    shown,
                    ..
                },
                _,
            )) => {
                drop(searches);
                self.shared.tap.unregister(&outbox);
                outbox.close();
                for terminal in shown.into_keys() {
                    self.apply_shown(terminal);
                }
            }
            Some((_, stream)) => {
                let _ = stream.shutdown(Shutdown::Both);
            }
            None => {}
        }
        self.hand_over(id);
    }

    /// Whether terminal `id` is shown by any attached connection's last word on it; `None` while
    /// none has one (`specs/sessions.md#operations`).
    fn shown_by_any(&self, id: TerminalId) -> Option<bool> {
        self.conns
            .values()
            .filter_map(|conn| match &conn.state {
                ConnState::Attached { shown, .. } => shown.get(&id).copied(),
                _ => None,
            })
            .reduce(|any, shown| any || shown)
    }

    /// Shows or hides terminal `id` as [`shown_by_any`](Self::shown_by_any) says, and leaves it
    /// as it is while no attached connection has a word on it.
    fn apply_shown(&self, id: TerminalId) {
        if let (Some(core), Some(shown)) = (&self.core, self.shown_by_any(id)) {
            core.set_terminal_shown(id, shown);
        }
    }

    /// Answers `end`: refuses, unless `force`, a Neovim waiting on the user, an unsaved buffer
    /// and a running program; otherwise ends the session.
    fn end(&mut self, force: bool) -> EndReply {
        let Some(core) = &self.core else {
            return EndReply {
                ended: true,
                ..EndReply::default()
            };
        };
        let mut answer = UnsavedAnswer::Clean;
        if !force {
            answer = core.request_unsaved();
            let programs = self.running_programs();
            let waiting = answer == UnsavedAnswer::Waiting;
            let unsaved = answer == UnsavedAnswer::Unsaved;
            if waiting || unsaved || !programs.is_empty() {
                return EndReply {
                    ended: false,
                    programs,
                    unsaved,
                    waiting,
                };
            }
        }
        self.end_searches();
        if let Some(core) = self.core.take() {
            if answer == UnsavedAnswer::NoAnswer {
                core.kill();
            } else if let Err(e) = core.shutdown() {
                tracing::warn!("the session's core did not shut down cleanly: {e}");
            }
        }
        self.forget_saved();
        EndReply {
            ended: true,
            ..EndReply::default()
        }
    }

    /// Answers `describe` on connection `id`, which attached nothing, with whether a buffer is
    /// modified: `None` when Neovim gives no answer or the session has ended.
    fn describe(&mut self, id: u64) {
        let Some(core) = &self.core else {
            return self.write_direct(id, &ServerMessage::Described { unsaved: None });
        };
        let unsaved = match core.request_unsaved() {
            UnsavedAnswer::Clean => Some(false),
            UnsavedAnswer::Unsaved => Some(true),
            UnsavedAnswer::Waiting | UnsavedAnswer::NoAnswer => None,
        };
        self.write_direct(id, &ServerMessage::Described { unsaved });
    }

    /// Answers `open` on connection `id`, which attached nothing: writes `opened`, then places
    /// `path` in the core's panes as a file opened from outside Wolf. A `wait` ends by writing
    /// `wait_ended` of id `0` to the connection.
    fn open(&mut self, id: u64, path: PathBuf, wait: bool) {
        if self.core.is_none() {
            return;
        }
        self.write_direct(id, &ServerMessage::Opened);
        let wait = if wait { self.unattached_wait(id) } else { None };
        if let Some(core) = &self.core {
            core.place_file(path, None, wait);
        }
    }

    /// A wait the core holds for connection `id`, which attached nothing: it ends by writing
    /// `wait_ended` of id `0` on the connection, and counts as connected while the client holds
    /// its end. `None` when the connection is gone or cannot be written.
    fn unattached_wait(&self, id: u64) -> Option<OpenWait> {
        let stream = self.conns.get(&id)?.stream.try_clone();
        let (writer, peer) = match stream.and_then(|s| Ok((s.try_clone()?, s))) {
            Ok(streams) => streams,
            Err(e) => {
                tracing::warn!("a session connection could not be written: {e}");
                return None;
            }
        };
        Some(OpenWait::relayed(
            move |status| {
                let written = encode(&ServerMessage::WaitEnded { id: 0, status })
                    .and_then(|bytes| Ok((&writer).write_all(&bytes)?));
                if let Err(e) = written {
                    tracing::warn!("a wait's end could not be written: {e}");
                }
            },
            move || open_channel::peer_connected(&peer),
        ))
    }

    /// Kills the core, keeping its swap files, which ends the session, and sends every attached
    /// client `ended`.
    fn kill(&mut self) -> bool {
        self.end_searches();
        if let Some(core) = self.core.take() {
            core.kill();
        }
        self.forget_saved();
        self.announce_end(None);
        false
    }

    /// Ends every search the server runs for a client, so that no walk or `rg` holds up the
    /// core's shutdown.
    fn end_searches(&mut self) {
        for conn in self.conns.values_mut() {
            if let ConnState::Attached { searches, .. } = &mut conn.state {
                searches.clear();
            }
        }
    }

    /// Starts the search `search` of connection `conn` on the core, a content search of `opts`
    /// or else a file search, replacing any of that ID, and sends what it holds at once.
    fn start_search(&mut self, conn: u64, search: u64, opts: Option<SearchOptions>) {
        let Some(core) = &self.core else {
            return;
        };
        let Some(ConnState::Attached {
            outbox, searches, ..
        }) = self.conns.get_mut(&conn).map(|c| &mut c.state)
        else {
            return;
        };
        let outbox = outbox.clone();
        let push = Box::new(move |bytes| outbox.push_other(bytes));
        let live = self.shared.served.clone();
        let served = match opts {
            Some(opts) => ServedSearch::content(core, search, opts, push, live),
            None => ServedSearch::file(core, search, push, live, self.search_frame),
        };
        searches.insert(search, served.clone());
        served.send();
    }

    /// Stops the saved-state writer, dropping what is pending, and deletes the session's row,
    /// since the session has ended.
    fn forget_saved(&mut self) {
        if let Some(writer) = self.saver.take() {
            writer.end();
        }
    }

    /// Waits up to [`CLOSE_WAIT`] for the writers to send what is queued, then shuts down each
    /// connection still writing and joins its writer.
    fn join_writers(&mut self) {
        let deadline = Instant::now() + CLOSE_WAIT;
        for (thread, stream) in self.writers.drain(..) {
            while !thread.is_finished() && Instant::now() < deadline {
                std::thread::sleep(CLOSE_POLL);
            }
            if !thread.is_finished() {
                let _ = stream.shutdown(Shutdown::Both);
            }
            let _ = thread.join();
        }
    }

    /// Closes every connection once what is queued for it is sent.
    fn close_all(&mut self) {
        for (_, conn) in self.conns.drain() {
            match conn.state {
                ConnState::Attached { outbox, .. } => {
                    self.shared.tap.unregister(&outbox);
                    outbox.close();
                }
                _ => {
                    let _ = conn.stream.shutdown(Shutdown::Both);
                }
            }
        }
    }

    /// A wait the core holds for client `conn`'s wait `wait`, which ends by sending the client
    /// `wait_ended`.
    fn relayed_wait(&self, conn: u64, wait: u64) -> OpenWait {
        let outbox = match self.conns.get(&conn).map(|c| &c.state) {
            Some(ConnState::Attached { outbox, .. }) => outbox.clone(),
            _ => Arc::new(Outbox::new(0)),
        };
        let connected = outbox.clone();
        OpenWait::relayed(
            move |status| match encode(&ServerMessage::WaitEnded { id: wait, status }) {
                Ok(bytes) => outbox.push_other(bytes),
                Err(e) => tracing::warn!("a wait's end did not encode: {e}"),
            },
            move || !connected.is_closed(),
        )
    }

    /// Runs `call` from connection `conn` on the core and returns what it answers.
    fn call(&mut self, conn: u64, call: Call) -> Result<Value, SessionError> {
        if let Some(name) = &self.panic_on {
            assert!(
                call_name(&call) != *name,
                "ServerOptions::panic_on names {name}"
            );
        }
        let wait = match &call {
            Call::WaitOn { wait, .. } => Some(self.relayed_wait(conn, *wait)),
            Call::PlaceFile {
                wait: Some(wait), ..
            } => Some(self.relayed_wait(conn, *wait)),
            _ => None,
        };
        let Some(core) = &self.core else {
            return Err(SessionError::Closed);
        };
        match call {
            Call::SendInput { event } => core.send_input(event),
            Call::SendInputPinned { generation, event } => {
                core.send_input_pinned(generation, event)
            }
            Call::WaitOn { path, .. } => {
                if let Some(wait) = wait {
                    core.wait_on(&path, wait);
                }
            }
            Call::EchoError { message } => core.echo_error(&message),
            Call::Paste { text } => core.paste(text),
            Call::OpenAt { path, line, col } => core.open_at(path, line, col),
            Call::SetBackground { dark } => core.set_background(dark),
            Call::HistoryBack { win } => core.history_back(win),
            Call::HistoryForward { win } => core.history_forward(win),
            Call::HistoryJump { win, index } => core.history_jump(win, index),
            Call::SwitchBuffer { win, bufnr } => core.switch_buffer(win, bufnr),
            Call::SplitPane { orientation } => core.split_pane(orientation),
            Call::ToggleFullWidth => core.toggle_full_width(),
            Call::FocusWin { win } => core.focus_win(win),
            Call::SetWindowCursor { win, view } => core.set_window_cursor(win, view),
            Call::ScrollToRow { win, row } => core.scroll_to_row(win, row),
            Call::SetUiFocus { gained } => core.set_ui_focus(gained),
            Call::SendMouse { ev } => core.send_mouse(ev),
            Call::SendScroll { ev } => core.send_scroll(ev),
            Call::Resize { cols, rows } => core.resize(cols, rows),
            Call::ResizeGrid { grid, cols, rows } => core.resize_grid(grid, cols, rows),
            Call::NewTerminal => core.new_terminal(),
            Call::TerminalKey { id, key } => core.terminal_key(id, key),
            Call::TerminalText { id, text } => core.terminal_text(id, &text),
            Call::TerminalPaste { id, text } => core.terminal_paste(id, &text),
            Call::TerminalMouse {
                id,
                event,
                cell_w_px,
                cell_h_px,
            } => core.terminal_mouse_scaled(id, event, (cell_w_px, cell_h_px)),
            Call::TerminalScroll {
                id,
                event,
                cell_w_px,
                cell_h_px,
            } => core.terminal_scroll_scaled(id, event, (cell_w_px, cell_h_px)),
            Call::TerminalScrollTo { id, offset } => core.terminal_scroll_to(id, offset),
            Call::TerminalFocus { id, gained } => core.terminal_focus(id, gained),
            Call::SetTerminalShown { id, shown } => {
                if let Some(ConnState::Attached { shown: words, .. }) =
                    self.conns.get_mut(&conn).map(|c| &mut c.state)
                {
                    words.insert(id, shown);
                }
                self.apply_shown(id);
            }
            Call::ResizeTerminal {
                id,
                cols,
                rows,
                cell_w_px,
                cell_h_px,
            } => core.resize_terminal(id, cols, rows, cell_w_px, cell_h_px),
            Call::CloseTerminal { id } => core.close_terminal(id),
            Call::SetPreviewScroll { win, scroll } => core.set_preview_scroll(win, scroll),
            Call::HoldView { pane, held } => core.hold_view(pane, held),
            Call::CopyVisualSelection => return to_value(&core.copy_visual_selection()),
            Call::Ignorecase => return to_value(&core.ignorecase()),
            Call::ListBuffers => return to_value(&core.list_buffers()),
            Call::OpenPreview => return to_value(&core.open_preview()),
            Call::RequestCloseTab => return to_value(&core.request_close_tab()),
            Call::RequestUnsaved => return to_value(&core.request_unsaved()),
            Call::ShowUnsaved => return to_value(&core.show_unsaved()),
            Call::EditSource => return to_value(&core.edit_source()),
            Call::PreviewFile { win, path } => return to_value(&core.preview_file(win, &path)),
            Call::PreviewBuffer { win, bufnr } => {
                return to_value(&core.preview_buffer(win, bufnr))
            }
            Call::PreviewInOther { target_win } => {
                return to_value(&core.preview_in_other(target_win))
            }
            Call::EditInOther { target_win } => return to_value(&core.edit_in_other(target_win)),
            Call::OpenSplitLeft { path } => return to_value(&core.open_split_left(&path)),
            Call::RebuildLayout { spec_json } => return to_value(&core.rebuild_layout(&spec_json)),
            Call::ToggleTerminal => return to_value(&core.toggle_terminal()),
            Call::OpenTerminal { target, command } => {
                return to_value(&core.open_terminal(target, command));
            }
            Call::BindTerminal { id, target } => return to_value(&core.bind_terminal(id, target)),
            Call::QueueBindTerminal { id, target } => {
                return to_value(&core.queue_bind_terminal(id, target));
            }
            Call::ShowTerminal { id } => return to_value(&core.show_terminal(id)),
            Call::RenameTerminal { id, name } => return to_value(&core.rename_terminal(id, &name)),
            Call::TerminalList => return to_value(&core.terminal_list()),
            Call::TerminalCwd { id } => return to_value(&core.terminal_cwd(id)),
            Call::TerminalSelectionText { id } => {
                return to_value(&core.terminal_selection_text(id))
            }
            Call::MayAutoRestart => return to_value(&core.may_auto_restart()),
            Call::RestartNvim => return to_value(&core.restart_nvim().map_err(|e| e.to_string())),
            Call::PaneOp { op } => core.pane_op(op),
            Call::RestorePanes { content } => core.restore_panes(&content),
            Call::PlaceFile { path, at, .. } => core.place_file(path, at, wait),
            Call::OtherPaneWindow { side } => return to_value(&core.other_pane_window(side)),
            Call::ToggleEditInPlace => return to_value(&core.toggle_edit_in_place()),
            Call::IsEditInPlaceActive => return to_value(&core.is_edit_in_place_active()),
            Call::SaveTabTo { id } => core.save_tab_as(id),
            Call::SeedTab { tab } => core.seed_tab(tab),
            Call::SetHasFolder { has_folder } => core.set_has_folder(has_folder),
            Call::SetSidebar { sidebar } => core.set_sidebar(sidebar),
            Call::CaptureViews => core.capture_views(),
            Call::Kill => {}
            Call::StartFileSearch { search } => self.start_search(conn, search, None),
            Call::StartSearch { search, opts } => self.start_search(conn, search, Some(opts)),
            Call::MruRecent => return to_value(&core.mru_recent()),
            Call::PreviewAsset { win, uri } => {
                return Ok(asset_value(core.preview_asset(win, &uri).as_ref()))
            }
        }
        Ok(Value::Nil)
    }
}

/// A connection's reader: posts each message it decodes to the server's thread, then the
/// connection's end.
fn read_conn(id: u64, mut stream: UnixStream, events: &Sender<ServerEvent>) {
    while let Ok(value) = wire::read_frame(&mut stream) {
        match ClientMessage::decode(value) {
            Ok(message) => {
                if events
                    .send(ServerEvent::Message(id, Box::new(message)))
                    .is_err()
                {
                    return;
                }
            }
            Err(e) => {
                tracing::warn!("a session client sent a message that does not decode: {e}");
                break;
            }
        }
    }
    let _ = events.send(ServerEvent::Closed(id));
}

/// The terminal frame of a session as a writer last sent it.
struct Sent {
    /// Its version.
    version: u64,
    /// Its width.
    cols: u16,
    /// Its height.
    rows: u16,
}

/// A connection's writer: sends what its outbox holds in order, a resync after its head and ahead
/// of the rest when the client is marked, and after each pass the terminal frames newer than
/// those it sent.
fn write_conn(mut stream: UnixStream, outbox: &Arc<Outbox>, shared: &Arc<Shared>) {
    let mut sent: HashMap<TerminalId, Sent> = HashMap::new();
    loop {
        let batch = outbox.take();
        let written = batch
            .items
            .iter()
            .try_for_each(|send| match send {
                Outgoing::Bytes(bytes) => stream.write_all(bytes),
                Outgoing::Frames => write_frames(&mut stream, &mut sent, shared),
            })
            .and_then(|()| {
                if batch.resync {
                    write_resync(&mut stream, outbox, shared)
                } else if batch.frames {
                    write_frames(&mut stream, &mut sent, shared)
                } else {
                    Ok(())
                }
            });
        if written.is_err() {
            outbox.close();
            break;
        }
        if batch.closed {
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}

/// Takes a resync for `outbox`'s client and writes it.
fn write_resync(
    stream: &mut UnixStream,
    outbox: &Arc<Outbox>,
    shared: &Arc<Shared>,
) -> std::io::Result<()> {
    let states = shared.take_states(|| {
        let _registry = shared.tap.outboxes.lock();
        outbox.resynced();
    });
    let attach = shared.attach(states);
    match encode(&ServerMessage::Resync(Box::new(attach))) {
        Ok(bytes) => stream.write_all(&bytes),
        Err(e) => {
            tracing::warn!("a resync did not encode: {e}");
            Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        }
    }
}

/// Writes a `frame` of each terminal whose frame is newer than the one sent, and `frame_gone` for
/// each sent one the registry no longer holds.
fn write_frames(
    stream: &mut UnixStream,
    sent: &mut HashMap<TerminalId, Sent>,
    shared: &Arc<Shared>,
) -> std::io::Result<()> {
    let frames = shared.terminals.frames();
    for (id, frame) in &frames {
        let last = sent.get(id);
        if last.is_some_and(|last| last.version >= frame.version) {
            continue;
        }
        let delta = frame_delta(*id, frame, last);
        sent.insert(
            *id,
            Sent {
                version: frame.version,
                cols: frame.cols,
                rows: frame.rows,
            },
        );
        write_message(stream, &ServerMessage::Frame(delta))?;
    }
    let gone: Vec<TerminalId> = sent
        .keys()
        .filter(|id| !frames.iter().any(|(live, _)| live == *id))
        .copied()
        .collect();
    for id in gone {
        sent.remove(&id);
        write_message(stream, &ServerMessage::FrameGone(id))?;
    }
    Ok(())
}

/// Encodes `message` and writes it.
fn write_message(stream: &mut UnixStream, message: &ServerMessage) -> std::io::Result<()> {
    let bytes =
        encode(message).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    stream.write_all(&bytes)
}

/// `frame` of session `id` with the rows that changed since `last`, or every row when nothing
/// was sent or the size changed.
fn frame_delta(id: TerminalId, frame: &TerminalFrame, last: Option<&Sent>) -> FrameDelta {
    let since = last
        .filter(|last| last.cols == frame.cols && last.rows == frame.rows)
        .map(|last| last.version);
    let changed = frame
        .row_cells
        .iter()
        .enumerate()
        .filter(|(row, _)| {
            since.is_none_or(|since| frame.row_versions.get(*row).is_none_or(|v| *v > since))
        })
        .filter_map(|(row, cells)| Some((u16::try_from(row).ok()?, cells.to_vec())))
        .collect();
    FrameDelta {
        id,
        version: frame.version,
        cols: frame.cols,
        rows: frame.rows,
        row_versions: frame.row_versions.clone(),
        cursor: frame.cursor,
        default_fg: frame.default_fg,
        default_bg: frame.default_bg,
        cursor_color: frame.cursor_color,
        selection: frame.selection.clone(),
        scrollbar: frame.scrollbar,
        mouse_tracking: frame.mouse_tracking,
        title: frame.title.clone(),
        pwd: frame.pwd.clone(),
        shell: frame.shell.clone(),
        exited: frame.exited,
        changed,
    }
}

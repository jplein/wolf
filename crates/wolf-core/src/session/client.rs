//! [`SessionClient`]: a session server's client, which satisfies [`CoreApi`] over one connection
//! (`specs/sessions.md#the-client`).
//!
//! A reader thread applies what the server sends: editor records and published changes to the
//! [`Replica`], the session state, terminal frames, commands, replies and wait ends, and fires
//! the wake. Everything a front-end reads comes from what it applied; a blocking query is a
//! request the server runs on its core. A search is mirrored from the updates its server streams
//! ([`searches`](crate::session::searches)).
//!
//! The reader thread also writes: the sizes and appearance the client holds as it becomes the
//! driver, and a `resync` when a `digest` disagrees with its replica
//! (`specs/sessions.md#the-driver`, `specs/sessions.md#divergence`). The held sizes' lock is taken
//! before the stream's, and before the replica's and the session state's while a switch reads
//! which grids and terminals remain; no path takes it under any of those.
//!
//! A resize is presented at once and sent as a request the caller does not wait for; until its
//! reply, each `state`'s layout is ignored (`specs/sessions.md#the-layout-echo`).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex, RwLock};
use rmpv::Value;
use serde::de::DeserializeOwned;

use crate::api::{
    canonical_home, file_pane_status, open_stores, pane_buffer, preview_page_of, recent_dirs_in,
    record_recent_dir_in, terminal_pane_status, window_cursor_in, CloseTabAnswer, CoreConfig,
    CoreError, SnapshotReadGuard, UnsavedAnswer, WindowCursor,
};
use crate::app_state::{Sidebar, Tab, TabContent};
use crate::app_state_store::AppStateStore;
use crate::buffer_picker::BufInfo;
use crate::command::Command;
use crate::command_mru::CommandMru;
use crate::core_api::CoreApi;
use crate::files::{EndHook, FileSearch, FileSearchState};
use crate::ids::{SessionId, TabId};
use crate::input::{InputEvent, KeyEvent, MouseEvent, ScrollEvent};
use crate::layout::{LayoutIntent, SplitOrientation};
use crate::liveness::Liveness;
use crate::markdown::PreviewTheme;
use crate::mru::FileEntry;
use crate::nav_history::{MenuRow, MAX_MENU_ROWS};
use crate::open_channel::OpenWait;
use crate::pane_model::{EditInPlaceToggle, OtherSide, PaneId, PaneLayout, PaneOp};
use crate::pane_status::PaneStatus;
use crate::preview::asset::PreviewAsset;
use crate::recent_dirs::RecentDirs;
use crate::redraw::Event;
use crate::render::{PreviewBody, SharedSnapshot, Snapshot, TabFiles};
use crate::search::{SearchHandles, SearchOptions, SearchSession, SearchState};
use crate::session::protocol::{
    asset_of, Call, ClientMessage, End, EndReply, FrameDelta, Hello, HelloReply, RecordedEvent,
    ServerMessage, SessionState,
};
use crate::session::replica::Replica;
use crate::session::searches::Mirrors;
use crate::session::server::SessionServer;
use crate::session::wire::{self, from_value};
use crate::session::{ClientOptions, ServerOptions, SessionError};
use crate::shared::WakeFn;
use crate::terminal::{
    TerminalCell, TerminalCommand, TerminalFrame, TerminalId, TerminalInfo, TerminalMouseEvent,
    TerminalScrollEvent, TerminalTarget,
};

/// The name of a client's reader thread.
const READER_THREAD_NAME: &str = "wolf-client-read";

/// A session server's client: a [`CoreApi`] over one connection to it.
///
/// It reads the snapshot from a [`Replica`] of the server's fold, which a reader thread of its
/// own folds and publishes into, firing the wake as an in-process core does. A read guard held
/// across a request holds the replica's publish, and so the reply behind it, until the request's
/// timeout.
pub struct SessionClient {
    /// The connection, for writes, shared with each search's end hook.
    stream: Arc<Mutex<UnixStream>>,
    /// What the reader thread shares.
    shared: Arc<ClientShared>,
    /// The replica's published snapshot.
    published: SharedSnapshot,
    /// The server's answer to the hello.
    hello: HelloReply,
    /// How it connected.
    opts: ClientOptions,
    /// The next request's id.
    next_request: AtomicU64,
    /// The next wait's id.
    next_wait: AtomicU64,
    /// The next search's id.
    next_search: AtomicU64,
    /// The pane layout version [`sync_panes`](CoreApi::sync_panes) last saw.
    layout_seen: AtomicU64,
    /// The recent folders.
    recent_dirs: RecentDirs,
    /// The command-palette recency.
    command_mru: CommandMru,
    /// The reader thread, until joined.
    reader: Option<JoinHandle<()>>,
    /// The server [`start_in_process`](Self::start_in_process) started, which the client owns.
    server: Option<SessionServer>,
}

/// What a client's reader thread shares with it.
struct ClientShared {
    /// The replica.
    replica: Mutex<Replica>,
    /// Neovim's working directory, as the replica takes it, under a lock of its own: a caller
    /// holding a read guard reads it while the reader thread, holding the replica, waits on that
    /// guard to publish.
    cwd: Mutex<Option<PathBuf>>,
    /// The session state, with its layout behind an `Arc`.
    state: Mutex<HeldState>,
    /// Each session's terminal frame.
    frames: Mutex<HashMap<TerminalId, Arc<TerminalFrame>>>,
    /// The commands the server forwarded.
    commands: Mutex<VecDeque<Command>>,
    /// The requests waiting for a reply.
    pending: Mutex<Pending>,
    /// The waits handed to the client, by its id.
    waits: Mutex<HashMap<u64, OpenWait>>,
    /// Whether the connection has ended.
    dead: Mutex<bool>,
    /// Signalled when the connection ends.
    ended: Condvar,
    /// Whether the server sent `ended` with `ended` true.
    session_ended: AtomicBool,
    /// The last `ended` the server sent, until [`SessionClient::end`] takes it.
    end_reply: Mutex<Option<EndReply>>,
    /// Signalled when an `ended` arrives and when the connection ends.
    end_answered: Condvar,
    /// Whether the client is the session's driver, as the server last said.
    driver: AtomicBool,
    /// The connection, for the reader thread's writes.
    stream: Arc<Mutex<UnixStream>>,
    /// The last of each size and the appearance the front-end gave, which the client sends as it
    /// becomes the driver.
    sizes: Mutex<Sizes>,
    /// Whether the client sent `resync` and has yet to be resynced, so no `digest` is checked.
    resync_asked: AtomicBool,
    /// The digests that disagreed with the replica.
    divergences: AtomicU64,
    /// The store the session state's tab is posted to, and what was last posted.
    store: Mutex<StorePost>,
    /// The searches the server runs for the client.
    mirrors: Mutex<Mirrors>,
    /// The front-end's wake.
    wake: WakeFn,
}

/// The session state a client holds.
struct HeldState {
    /// The state.
    state: SessionState,
    /// The pane layout the client presents, shared with callers: the state's, or its own echo.
    layout: Arc<PaneLayout>,
    /// The request ID of the client's latest resize, until its reply.
    echo: Option<u64>,
}

impl HeldState {
    /// Presents `layout` when it differs from the presented one but for its version, under the
    /// version one past the presented one; answers whether it did.
    fn present(&mut self, mut layout: PaneLayout) -> bool {
        layout.version = self.layout.version;
        if layout == *self.layout {
            return false;
        }
        layout.version = self.layout.version.wrapping_add(1);
        self.layout = Arc::new(layout);
        true
    }
}

/// The last of each size and the appearance a client's front-end gave.
#[derive(Default)]
struct Sizes {
    /// The last `resize`.
    screen: Option<(u16, u16)>,
    /// Each grid's last `resize_grid`.
    grids: BTreeMap<u64, (u16, u16)>,
    /// Each terminal's last `resize_terminal`, its cell size the last nonzero one.
    terminals: BTreeMap<TerminalId, (u16, u16, u32, u32)>,
    /// The last `set_background`.
    dark: Option<bool>,
    /// The last `pane_op` of `SetArea`.
    area: Option<(u16, u16)>,
}

impl Sizes {
    /// The calls that give the session every size and the appearance held: the appearance, then
    /// the screen, then the pane area, then each grid and each terminal.
    fn calls(&self) -> Vec<Call> {
        let mut calls = Vec::new();
        if let Some(dark) = self.dark {
            calls.push(Call::SetBackground { dark });
        }
        if let Some((cols, rows)) = self.screen {
            calls.push(Call::Resize { cols, rows });
        }
        if let Some((cols, rows)) = self.area {
            calls.push(Call::PaneOp {
                op: PaneOp::SetArea { cols, rows },
            });
        }
        for (&grid, &(cols, rows)) in &self.grids {
            calls.push(Call::ResizeGrid { grid, cols, rows });
        }
        for (&id, &(cols, rows, cell_w_px, cell_h_px)) in &self.terminals {
            calls.push(Call::ResizeTerminal {
                id,
                cols,
                rows,
                cell_w_px,
                cell_h_px,
            });
        }
        calls
    }
}

/// The requests waiting for a reply.
#[derive(Default)]
struct Pending {
    /// Each request's reply channel, by id.
    replies: HashMap<u64, mpsc::Sender<Value>>,
    /// The connection has ended, so no request is sent.
    closed: bool,
}

/// Where a client posts the session state's tab.
#[derive(Default)]
struct StorePost {
    /// The store and the ID the tab is posted under.
    target: Option<(AppStateStore, TabId)>,
    /// The tab last posted.
    posted: Option<Tab>,
}

impl SessionClient {
    /// Connects over `stream`: sends a hello, reads the server's answer and its `attach`, and
    /// starts the reader thread, which fires `wake` as an in-process core does.
    ///
    /// Ignores `SIGPIPE` for the process, as [`WolfCore::start`](crate::WolfCore::start) does, so
    /// a write to a server that has gone fails rather than kills a host that keeps the default.
    ///
    /// # Errors
    ///
    /// [`SessionError::Version`] when the server speaks another protocol version, and any error
    /// of the connection or the decoding of its first messages.
    pub fn connect(
        stream: UnixStream,
        wake: WakeFn,
        opts: ClientOptions,
    ) -> Result<Self, SessionError> {
        // SAFETY: setting a disposition to `SIG_IGN` installs no handler.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
        let mut reader = stream.try_clone()?;
        reader.set_read_timeout(Some(opts.request_timeout))?;
        let hello = ClientMessage::Hello(Hello {
            machine: opts.machine.clone(),
            protocol: opts.protocol,
            tab: opts.tab,
        });
        wire::write_frame(&mut &stream, &hello.encode()?)?;
        let hello = match read_message(&mut reader)? {
            ServerMessage::Hello(reply) if reply.protocol == opts.protocol => reply,
            ServerMessage::Hello(reply) => {
                return Err(SessionError::Version {
                    server: reply.protocol,
                })
            }
            other => {
                return Err(SessionError::Protocol(format!(
                    "a server answered a hello with {other:?}"
                )))
            }
        };
        let attach = match read_message(&mut reader)? {
            ServerMessage::Attach(attach) => *attach,
            other => {
                return Err(SessionError::Protocol(format!(
                    "a server followed its hello with {other:?}"
                )))
            }
        };
        // macOS refuses the option, EINVAL, once the server has closed its end, which the reader
        // then reads as the connection's end.
        let _ = reader.set_read_timeout(None);

        let (_, recent_dirs, command_mru, _, _) = open_stores();
        let state = attach.state.clone();
        let replica = Replica::new(attach);
        let published = replica.shared();
        let stream = Arc::new(Mutex::new(stream));
        let shared = Arc::new(ClientShared {
            cwd: Mutex::new(replica.live_cwd()),
            replica: Mutex::new(replica),
            state: Mutex::new(HeldState {
                layout: Arc::new(state.pane_layout.clone()),
                state,
                echo: None,
            }),
            frames: Mutex::new(HashMap::new()),
            commands: Mutex::new(VecDeque::new()),
            pending: Mutex::new(Pending::default()),
            waits: Mutex::new(HashMap::new()),
            dead: Mutex::new(false),
            ended: Condvar::new(),
            session_ended: AtomicBool::new(false),
            end_reply: Mutex::new(None),
            end_answered: Condvar::new(),
            driver: AtomicBool::new(true),
            stream: stream.clone(),
            sizes: Mutex::new(Sizes::default()),
            resync_asked: AtomicBool::new(false),
            divergences: AtomicU64::new(0),
            store: Mutex::new(StorePost::default()),
            mirrors: Mutex::new(Mirrors::default()),
            wake,
        });
        let applier = shared.clone();
        let reader = std::thread::Builder::new()
            .name(READER_THREAD_NAME.to_owned())
            .spawn(move || applier.read(reader))?;
        Ok(Self {
            stream,
            shared,
            published,
            hello,
            opts,
            next_request: AtomicU64::new(1),
            next_wait: AtomicU64::new(1),
            next_search: AtomicU64::new(1),
            layout_seen: AtomicU64::new(u64::MAX),
            recent_dirs,
            command_mru,
            reader: Some(reader),
            server: None,
        })
    }

    /// Starts a [`SessionServer`] with `cfg` and [`ServerOptions::default`], and connects to it.
    /// The client owns the server: it joins it after [`shutdown`](CoreApi::shutdown) or
    /// [`kill`](CoreApi::kill), ends the session when dropped, and gives the server's core the ID
    /// [`set_session_id`](CoreApi::set_session_id) names.
    ///
    /// # Errors
    ///
    /// The server's start error, or [`CoreError::Session`] when the connection fails.
    pub fn start_in_process(
        cfg: CoreConfig,
        wake: WakeFn,
        opts: ClientOptions,
    ) -> Result<Self, CoreError> {
        let server = SessionServer::start(cfg, ServerOptions::default())?;
        let stream = server.connect().map_err(SessionError::Io)?;
        let mut client = Self::connect(stream, wake, opts)?;
        client.server = Some(server);
        Ok(client)
    }

    /// The server's answer to the hello.
    #[must_use]
    pub fn hello(&self) -> &HelloReply {
        &self.hello
    }

    /// The replica's fold state and published snapshot.
    #[must_use]
    pub fn replica_states(&self) -> (Snapshot, Snapshot) {
        let replica = self.shared.replica.lock();
        (
            replica.fold_state().clone(),
            Snapshot::clone(&replica.published()),
        )
    }

    /// Sends `end` on this connection and returns the server's `ended`: the session ended, or the
    /// reasons it refused, which only this client is sent.
    ///
    /// # Errors
    ///
    /// [`SessionError::Closed`] when the connection ends before an answer, a timed-out
    /// [`SessionError::Io`] when none arrives within the request timeout, and any error of the
    /// send.
    pub fn end(&self, force: bool) -> Result<EndReply, SessionError> {
        self.ender().end(force)
    }

    /// A [`SessionEnder`] of this connection, which may end the session from any thread.
    #[must_use]
    pub fn ender(&self) -> SessionEnder {
        SessionEnder {
            stream: self.stream.clone(),
            shared: self.shared.clone(),
            timeout: self.opts.request_timeout,
        }
    }

    /// Detaches from the session, which goes on running: forgets the tab in an attached store,
    /// then closes the connection. An owned server's session ends with it, as on a drop.
    pub fn detach(self) {
        if let Some((store, id)) = self.shared.store.lock().target.take() {
            store.forget_tab(id);
        }
    }

    /// Whether the server sent `ended` with `ended` true: the session ended, by this client's
    /// `end` or another's, a `kill` or a quit in its Neovim.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.shared.session_ended.load(Ordering::SeqCst)
    }

    /// Whether the connection stands.
    #[must_use]
    pub fn connected(&self) -> bool {
        !*self.shared.dead.lock()
    }

    /// Whether the client is the session's driver, as the server's last `driver` said; `true`
    /// until it says otherwise.
    #[must_use]
    pub fn is_driver(&self) -> bool {
        self.shared.driver.load(Ordering::SeqCst)
    }

    /// Sends `drive`, which makes the client the session's driver once the server takes it.
    pub fn take_driver(&self) {
        if let Err(e) = self.send(&ClientMessage::Drive) {
            tracing::debug!("a session's drive was not sent: {e}");
        }
    }

    /// How many `digest`s disagreed with the replica, each of which sent `resync`
    /// (`specs/sessions.md#divergence`).
    #[must_use]
    pub fn divergences(&self) -> u64 {
        self.shared.divergences.load(Ordering::SeqCst)
    }

    /// A test's seam: makes the replica's fold disagree with the server's until the next resync,
    /// which the next `digest` finds. No front-end calls it.
    pub fn diverge(&self) {
        self.shared.replica.lock().diverge();
    }

    /// Holds a size or the appearance with `hold`, and sends `call` while the client drives;
    /// under the held sizes' lock, so a switch's replay neither loses it nor follows it.
    fn hold_size(&self, hold: impl FnOnce(&mut Sizes), call: Call) {
        let mut sizes = self.shared.sizes.lock();
        hold(&mut sizes);
        if self.shared.driver.load(Ordering::SeqCst) {
            self.op(call);
        }
    }

    /// The cell size, in pixels, the client holds for terminal `id`; `(0, 0)` for none.
    fn cell_px(&self, id: TerminalId) -> (u32, u32) {
        self.shared
            .sizes
            .lock()
            .terminals
            .get(&id)
            .map_or((0, 0), |&(_, _, w, h)| (w, h))
    }

    /// Sends `message`.
    fn send(&self, message: &ClientMessage) -> Result<(), SessionError> {
        send_on(&self.stream, message)
    }

    /// Sends `call` as an operation.
    fn op(&self, call: Call) {
        if let Err(e) = self.send(&ClientMessage::Op(call)) {
            tracing::debug!("a session operation was not sent: {e}");
        }
    }

    /// Sends `call` as a request and returns the reply's value.
    fn request_value(&self, call: Call) -> Result<Value, SessionError> {
        let id = self.next_request.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = self.shared.pending.lock();
            if pending.closed {
                return Err(SessionError::Closed);
            }
            pending.replies.insert(id, tx);
        }
        if let Err(e) = self.send(&ClientMessage::Request { id, call }) {
            self.shared.pending.lock().replies.remove(&id);
            return Err(e);
        }
        match rx.recv_timeout(self.opts.request_timeout) {
            Ok(value) => Ok(value),
            Err(RecvTimeoutError::Timeout) => {
                self.shared.pending.lock().replies.remove(&id);
                Err(SessionError::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the request timed out",
                )))
            }
            Err(RecvTimeoutError::Disconnected) => Err(SessionError::Closed),
        }
    }

    /// Sends `call` as a request and returns the reply as a `T`, or `fallback`, logged, on a
    /// timeout, a lost connection or a value that does not decode.
    fn request<T: DeserializeOwned>(&self, what: &str, call: Call, fallback: T) -> T {
        match self.request_value(call).and_then(from_value) {
            Ok(value) => value,
            Err(e) => {
                tracing::warn!("{what} failed: {e}");
                fallback
            }
        }
    }

    /// Presents `op`, a resize, over the pane area held, and sends it as a request whose reply
    /// ends the echo (`specs/sessions.md#the-layout-echo`).
    fn echo(&self, op: PaneOp) {
        let area = self.shared.sizes.lock().area.unwrap_or((0, 0));
        let id = self.next_request.fetch_add(1, Ordering::SeqCst);
        {
            let mut held = self.shared.state.lock();
            let mut layout = PaneLayout::clone(&held.layout);
            if layout.apply_resize(&op, area) {
                held.present(layout);
            }
            held.echo = Some(id);
        }
        let call = Call::PaneOp { op };
        if let Err(e) = self.send(&ClientMessage::Request { id, call }) {
            tracing::warn!("pane_op failed: {e}");
            self.shared.end_echo(id);
        }
    }

    /// Sends `call` as a request whose method returns nothing, and returns once the server
    /// applied it.
    fn request_unit(&self, what: &str, call: Call) {
        if let Err(e) = self.request_value(call) {
            tracing::warn!("{what} failed: {e}");
        }
    }

    /// Holds `wait` under a fresh id and returns the id.
    fn hold_wait(&self, wait: OpenWait) -> u64 {
        let id = self.next_wait.fetch_add(1, Ordering::SeqCst);
        if *self.shared.dead.lock() {
            wait.end(1);
        } else {
            self.shared.waits.lock().insert(id, wait);
        }
        id
    }

    /// The next search's ID, and the hook that ends it: it forgets the search's mirror and sends
    /// `end_search`, a write that fails silently once the client has gone.
    fn next_search(&self) -> (u64, EndHook) {
        let search = self.next_search.fetch_add(1, Ordering::SeqCst);
        let stream = self.stream.clone();
        let shared: Weak<ClientShared> = Arc::downgrade(&self.shared);
        let end = EndHook::new(move || {
            if let Some(shared) = shared.upgrade() {
                shared.mirrors.lock().remove(search);
            }
            let _ = send_on(&stream, &ClientMessage::EndSearch { search });
        });
        (search, end)
    }

    /// A read of the session state.
    fn state<T>(&self, read: impl FnOnce(&SessionState) -> T) -> T {
        read(&self.shared.state.lock().state)
    }

    /// Ends the connection's session with `end`, waits for the connection's end, forgets the
    /// tab in an attached store, and joins an owned server.
    fn finish(mut self, end: impl FnOnce(&Self)) {
        if let Some((store, id)) = self.shared.store.lock().target.take() {
            store.forget_tab(id);
        }
        end(&self);
        self.shared.wait_dead(self.opts.request_timeout);
        if let Some(server) = self.server.take() {
            server.join();
        }
    }
}

/// Ends a [`SessionClient`]'s session from any thread, as [`SessionClient::end`] does, so a
/// front-end can wait for the server's answer off its main thread.
#[derive(Clone)]
pub struct SessionEnder {
    /// The client's connection.
    stream: Arc<Mutex<UnixStream>>,
    /// What the client's reader thread shares.
    shared: Arc<ClientShared>,
    /// The client's request timeout.
    timeout: Duration,
}

impl SessionEnder {
    /// Sends `end` on the client's connection and returns the server's `ended`: the session
    /// ended, or the reasons it refused, which only this client is sent.
    ///
    /// # Errors
    ///
    /// [`SessionError::Closed`] when the connection ends before an answer, a timed-out
    /// [`SessionError::Io`] when none arrives within the request timeout, and any error of the
    /// send.
    pub fn end(&self, force: bool) -> Result<EndReply, SessionError> {
        self.shared.end_reply.lock().take();
        send_on(&self.stream, &ClientMessage::End(End { force }))?;
        let deadline = Instant::now() + self.timeout;
        let mut slot = self.shared.end_reply.lock();
        loop {
            if let Some(reply) = slot.take() {
                return Ok(reply);
            }
            if *self.shared.dead.lock() {
                return Err(SessionError::Closed);
            }
            if self
                .shared
                .end_answered
                .wait_until(&mut slot, deadline)
                .timed_out()
            {
                return Err(SessionError::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the end timed out",
                )));
            }
        }
    }
}

impl Drop for SessionClient {
    fn drop(&mut self) {
        let _ = self.stream.lock().shutdown(std::net::Shutdown::Both);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        let waits: Vec<OpenWait> = self.shared.waits.lock().drain().map(|(_, w)| w).collect();
        drop(waits);
        drop(self.server.take());
    }
}

impl ClientShared {
    /// The reader thread: applies every message until the connection ends, then marks it dead.
    fn read(&self, mut stream: UnixStream) {
        while let Ok(value) = wire::read_frame(&mut stream) {
            match ServerMessage::decode(value) {
                Ok(message) => self.apply(message),
                Err(e) => {
                    tracing::warn!("a session server sent a message that does not decode: {e}");
                    break;
                }
            }
        }
        self.connection_ended();
    }

    /// Applies one message from the server.
    fn apply(&self, message: ServerMessage) {
        let wake = match message {
            ServerMessage::Editor(record) => {
                if let RecordedEvent::Decoded(Event::Cwd { dir, .. }) = &record.event {
                    *self.cwd.lock() = Some(dir.clone());
                }
                self.replica.lock().apply(ServerMessage::Editor(record))
            }
            message @ ServerMessage::Published(_) => self.replica.lock().apply(message),
            ServerMessage::Resync(attach) | ServerMessage::Attach(attach) => {
                self.set_state(attach.state.clone());
                (*self.cwd.lock()).clone_from(&attach.cwd);
                let wake = self.replica.lock().apply(ServerMessage::Resync(attach));
                self.resync_asked.store(false, Ordering::SeqCst);
                wake
            }
            ServerMessage::State(state) => {
                self.set_state(*state);
                true
            }
            ServerMessage::Frame(delta) => {
                let mut frames = self.frames.lock();
                let frame = rebuild_frame(frames.get(&delta.id), delta);
                frames.insert(frame.0, Arc::new(frame.1));
                true
            }
            ServerMessage::FrameGone(id) => {
                self.frames.lock().remove(&id);
                true
            }
            ServerMessage::Commands(commands) => {
                self.commands.lock().extend(commands);
                true
            }
            ServerMessage::Reply { id, value } => {
                if let Some(reply) = self.pending.lock().replies.remove(&id) {
                    let _ = reply.send(value);
                }
                self.end_echo(id)
            }
            ServerMessage::WaitEnded { id, status } => {
                let wait = self.waits.lock().remove(&id);
                if let Some(wait) = wait {
                    wait.end(status);
                }
                false
            }
            ServerMessage::Ended(reply) => {
                if reply.ended {
                    self.session_ended.store(true, Ordering::SeqCst);
                }
                *self.end_reply.lock() = Some(reply);
                self.end_answered.notify_all();
                true
            }
            ServerMessage::Driver(driver) => {
                self.set_driver(driver);
                true
            }
            ServerMessage::Digest(digest) => {
                self.check_digest(digest);
                false
            }
            ServerMessage::FileSearch(update) => {
                let search_wake = self.mirrors.lock().apply_file(update);
                if let Some(search_wake) = search_wake {
                    search_wake();
                }
                false
            }
            ServerMessage::Search(update) => {
                let search_wake = self.mirrors.lock().apply_content(update);
                if let Some(search_wake) = search_wake {
                    search_wake();
                }
                false
            }
            ServerMessage::Hello(_) | ServerMessage::Described { .. } | ServerMessage::Opened => {
                false
            }
        };
        if wake {
            (self.wake)();
        }
    }

    /// Takes the server's `driver`. A client that becomes the driver first sends every size and
    /// the appearance it holds, forgetting those of grids its replica no longer publishes and of
    /// terminals the session no longer runs, so its next call follows them.
    fn set_driver(&self, driver: bool) {
        let mut sizes = self.sizes.lock();
        if driver && !self.driver.load(Ordering::SeqCst) {
            {
                let replica = self.replica.lock();
                let published = replica.published();
                sizes
                    .grids
                    .retain(|grid, _| published.grids.contains_key(grid));
            }
            {
                let held = self.state.lock();
                let live = &held.state.live_terminals;
                sizes.terminals.retain(|id, _| live.contains(id));
            }
            for call in sizes.calls() {
                if let Err(e) = send_on(&self.stream, &ClientMessage::Op(call)) {
                    tracing::debug!("a held size was not sent: {e}");
                    break;
                }
            }
        }
        self.driver.store(driver, Ordering::SeqCst);
    }

    /// Checks the server's `digest` against the replica, unless a resync is already asked; on a
    /// difference it logs both, counts it and asks a resync.
    fn check_digest(&self, server: u64) {
        if self.resync_asked.load(Ordering::SeqCst) {
            return;
        }
        let ours = self.replica.lock().digest();
        if ours == server {
            return;
        }
        tracing::warn!(
            "the session's replica diverged from its server: digest {ours:#018x}, the server's \
             {server:#018x}; resynchronizing"
        );
        self.divergences.fetch_add(1, Ordering::SeqCst);
        self.resync_asked.store(true, Ordering::SeqCst);
        if let Err(e) = send_on(&self.stream, &ClientMessage::Resync) {
            tracing::debug!("a session's resync was not sent: {e}");
        }
    }

    /// Takes `state`, presenting its layout unless an echo stands, and posts its tab to an
    /// attached store when it differs from the last.
    fn set_state(&self, state: SessionState) {
        {
            let mut store = self.store.lock();
            let store = &mut *store;
            if let Some((target, id)) = &store.target {
                if store.posted != state.saved_tab {
                    if let Some(tab) = &state.saved_tab {
                        let mut posted = tab.clone();
                        // The server's core carries the ID of the client that set it last.
                        posted.id = *id;
                        target.set_tab(*id, posted);
                    }
                    store.posted.clone_from(&state.saved_tab);
                }
            }
        }
        let mut held = self.state.lock();
        if held.echo.is_none() {
            held.present(state.pane_layout.clone());
        }
        held.state = state;
    }

    /// Ends the echo of request `id` when it is the latest resize's, presenting the session
    /// state's layout; answers whether that presented a new layout.
    fn end_echo(&self, id: u64) -> bool {
        let mut held = self.state.lock();
        if held.echo != Some(id) {
            return false;
        }
        held.echo = None;
        let layout = held.state.pane_layout.clone();
        held.present(layout)
    }

    /// Marks the connection dead: every pending request answers its fallback at once, every held
    /// wait answers `1`, and the front-end wakes.
    fn connection_ended(&self) {
        let replies = {
            let mut pending = self.pending.lock();
            pending.closed = true;
            std::mem::take(&mut pending.replies)
        };
        drop(replies);
        let waits: Vec<OpenWait> = self.waits.lock().drain().map(|(_, w)| w).collect();
        drop(waits);
        *self.dead.lock() = true;
        self.ended.notify_all();
        {
            let _slot = self.end_reply.lock();
            self.end_answered.notify_all();
        }
        (self.wake)();
    }

    /// Waits up to `timeout` for the connection to end.
    fn wait_dead(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut dead = self.dead.lock();
        while !*dead {
            if self.ended.wait_until(&mut dead, deadline).timed_out() {
                return;
            }
        }
    }
}

/// Encodes `message` and writes it to `stream`.
fn send_on(stream: &Mutex<UnixStream>, message: &ClientMessage) -> Result<(), SessionError> {
    let value = message.encode()?;
    let mut stream = stream.lock();
    wire::write_frame(&mut *stream, &value)?;
    Ok(())
}

/// Reads and decodes the next message, [`SessionError::Closed`] at the end of the stream.
fn read_message(stream: &mut UnixStream) -> Result<ServerMessage, SessionError> {
    match wire::read_frame(stream) {
        Ok(value) => ServerMessage::decode(value),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Err(SessionError::Closed),
        Err(e) => Err(SessionError::Io(e)),
    }
}

/// The frame `delta` describes, its unchanged rows shared with `previous` when the size is the
/// same.
fn rebuild_frame(
    previous: Option<&Arc<TerminalFrame>>,
    delta: FrameDelta,
) -> (TerminalId, TerminalFrame) {
    let rows = usize::from(delta.rows);
    let mut row_cells: Vec<Arc<[TerminalCell]>> = match previous {
        Some(previous) if previous.cols == delta.cols && previous.rows == delta.rows => {
            previous.row_cells.clone()
        }
        _ => {
            let blank: Arc<[TerminalCell]> =
                vec![TerminalCell::default(); usize::from(delta.cols)].into();
            vec![blank; rows]
        }
    };
    for (row, cells) in delta.changed {
        if let Some(slot) = row_cells.get_mut(usize::from(row)) {
            *slot = cells.into();
        }
    }
    let frame = TerminalFrame {
        version: delta.version,
        cols: delta.cols,
        rows: delta.rows,
        row_cells,
        row_versions: delta.row_versions,
        cursor: delta.cursor,
        default_fg: delta.default_fg,
        default_bg: delta.default_bg,
        cursor_color: delta.cursor_color,
        selection: delta.selection,
        scrollbar: delta.scrollbar,
        mouse_tracking: delta.mouse_tracking,
        title: delta.title,
        pwd: delta.pwd,
        shell: delta.shell,
        exited: delta.exited,
    };
    (delta.id, frame)
}

impl CoreApi for SessionClient {
    fn read_snapshot(&self) -> SnapshotReadGuard {
        SnapshotReadGuard::new(self.published.read_arc())
    }

    fn send_input(&self, event: InputEvent) {
        self.op(Call::SendInput { event });
    }

    fn send_input_pinned(&self, generation: u64, event: InputEvent) {
        self.op(Call::SendInputPinned { generation, event });
    }

    fn restart_generation(&self) -> u64 {
        self.state(|s| s.restart_generation)
    }

    fn wait_on(&self, path: &Path, wait: OpenWait) {
        let wait = self.hold_wait(wait);
        self.op(Call::WaitOn {
            path: path.to_owned(),
            wait,
        });
    }

    fn echo_error(&self, message: &str) {
        self.op(Call::EchoError {
            message: message.to_owned(),
        });
    }

    fn copy_visual_selection(&self) -> Option<String> {
        self.request("copy_visual_selection", Call::CopyVisualSelection, None)
    }

    fn paste(&self, text: String) {
        self.op(Call::Paste { text });
    }

    fn open_at(&self, path: PathBuf, line: u64, col: u64) {
        self.op(Call::OpenAt { path, line, col });
    }

    fn ignorecase(&self) -> bool {
        self.request("ignorecase", Call::Ignorecase, false)
    }

    fn set_background(&self, dark: bool) {
        self.hold_size(
            |sizes| sizes.dark = Some(dark),
            Call::SetBackground { dark },
        );
    }

    fn list_buffers(&self) -> Vec<BufInfo> {
        self.request("list_buffers", Call::ListBuffers, Vec::new())
    }

    fn preview_body(&self, source_bufnr: i64) -> Option<PreviewBody> {
        self.published
            .read()
            .preview_bodies
            .get(&source_bufnr)
            .cloned()
    }

    fn preview_page(&self, source_bufnr: i64, theme: PreviewTheme, root_style: &str) -> String {
        preview_page_of(self.preview_body(source_bufnr).as_ref(), theme, root_style)
    }

    fn preview_asset(&self, win: i64, uri: &str) -> Option<PreviewAsset> {
        let call = Call::PreviewAsset {
            win,
            uri: uri.to_owned(),
        };
        match self.request_value(call) {
            Ok(value) => asset_of(value),
            Err(e) => {
                tracing::warn!("preview_asset failed: {e}");
                None
            }
        }
    }

    fn open_preview(&self) -> i64 {
        self.request("open_preview", Call::OpenPreview, 0)
    }

    fn request_close_tab(&self) -> CloseTabAnswer {
        self.request(
            "request_close_tab",
            Call::RequestCloseTab,
            CloseTabAnswer::NoAnswer,
        )
    }

    fn request_unsaved(&self) -> UnsavedAnswer {
        self.request(
            "request_unsaved",
            Call::RequestUnsaved,
            UnsavedAnswer::NoAnswer,
        )
    }

    fn show_unsaved(&self) -> bool {
        self.request("show_unsaved", Call::ShowUnsaved, false)
    }

    fn edit_source(&self) -> i64 {
        self.request("edit_source", Call::EditSource, 0)
    }

    fn preview_file(&self, win: i64, path: &str) -> i64 {
        let call = Call::PreviewFile {
            win,
            path: path.to_owned(),
        };
        self.request("preview_file", call, 0)
    }

    fn preview_buffer(&self, win: i64, bufnr: i64) -> i64 {
        self.request("preview_buffer", Call::PreviewBuffer { win, bufnr }, 0)
    }

    fn preview_in_other(&self, target_win: i64) -> i64 {
        self.request("preview_in_other", Call::PreviewInOther { target_win }, 0)
    }

    fn edit_in_other(&self, target_win: i64) -> i64 {
        self.request("edit_in_other", Call::EditInOther { target_win }, 0)
    }

    fn open_split_left(&self, path: &Path) -> i64 {
        let call = Call::OpenSplitLeft {
            path: path.to_owned(),
        };
        self.request("open_split_left", call, 0)
    }

    fn history_can_back(&self, win: i64) -> bool {
        self.state(|s| s.nav_history.can_back(win))
    }

    fn history_can_forward(&self, win: i64) -> bool {
        self.state(|s| s.nav_history.can_forward(win))
    }

    fn history_back(&self, win: i64) {
        self.op(Call::HistoryBack { win });
    }

    fn history_forward(&self, win: i64) {
        self.op(Call::HistoryForward { win });
    }

    fn history_jump(&self, win: i64, index: usize) {
        self.op(Call::HistoryJump { win, index });
    }

    fn history_entries(&self, win: i64) -> Vec<MenuRow> {
        self.state(|s| {
            s.nav_history
                .menu_rows(win, MAX_MENU_ROWS, canonical_home())
        })
    }

    fn history_preview_scroll(&self, win: i64, source: &Path) -> Option<f64> {
        self.state(|s| s.nav_history.preview_scroll(win, source))
    }

    fn is_markdown_active(&self) -> bool {
        self.read_snapshot().is_markdown_active()
    }

    fn is_preview_active(&self) -> bool {
        self.read_snapshot().is_preview_active()
    }

    fn is_full_width_active(&self) -> bool {
        self.read_snapshot().is_full_width_active()
    }

    fn full_width_for_win(&self, win: i64) -> bool {
        self.read_snapshot().full_width_for_win(win)
    }

    fn rebuild_layout(&self, spec_json: &str) -> Vec<i64> {
        let call = Call::RebuildLayout {
            spec_json: spec_json.to_owned(),
        };
        self.request("rebuild_layout", call, Vec::new())
    }

    fn window_cursor(&self, win: i64) -> Option<WindowCursor> {
        window_cursor_in(&self.published.read(), win)
    }

    fn switch_buffer(&self, win: i64, bufnr: i64) {
        self.op(Call::SwitchBuffer { win, bufnr });
    }

    fn toggle_terminal(&self) -> bool {
        self.request("toggle_terminal", Call::ToggleTerminal, false)
    }

    fn drawer_terminal(&self) -> Option<TerminalId> {
        self.state(|s| s.drawer_terminal)
    }

    fn split_pane(&self, orientation: SplitOrientation) {
        self.op(Call::SplitPane { orientation });
    }

    fn toggle_full_width(&self) {
        self.op(Call::ToggleFullWidth);
    }

    fn drain_intents(&self) -> Vec<LayoutIntent> {
        Vec::new()
    }

    fn has_pending_intents(&self) -> bool {
        false
    }

    fn drain_commands(&self) -> Vec<Command> {
        self.shared.commands.lock().drain(..).collect()
    }

    fn focus_win(&self, win: i64) {
        self.op(Call::FocusWin { win });
    }

    fn set_window_cursor(&self, win: i64, view: WindowCursor) {
        self.op(Call::SetWindowCursor { win, view });
    }

    fn scroll_to_row(&self, win: i64, row: u64) {
        self.op(Call::ScrollToRow { win, row });
    }

    fn set_ui_focus(&self, gained: bool) {
        self.op(Call::SetUiFocus { gained });
    }

    fn send_mouse(&self, ev: MouseEvent) {
        self.op(Call::SendMouse { ev });
    }

    fn send_scroll(&self, ev: ScrollEvent) {
        self.op(Call::SendScroll { ev });
    }

    fn mru_recent(&self) -> Vec<FileEntry> {
        self.request("mru_recent", Call::MruRecent, Vec::new())
    }

    fn recent_dirs(&self) -> Vec<PathBuf> {
        recent_dirs_in(&self.recent_dirs)
    }

    fn record_recent_dir(&self, dir: &Path) {
        record_recent_dir_in(&self.recent_dirs, dir);
    }

    fn command_mru(&self) -> CommandMru {
        self.command_mru.clone()
    }

    fn live_cwd(&self) -> Option<PathBuf> {
        self.shared.cwd.lock().clone()
    }

    fn pane_status(&self, grid: u64) -> PaneStatus {
        let (buf, terminal) = pane_buffer(&self.read_snapshot(), grid);
        if let Some(id) = terminal {
            let named = self.state(|s| {
                s.terminal_names
                    .iter()
                    .find(|(terminal, _)| *terminal == id)
                    .map(|(_, name)| name.clone())
            });
            let name = named.or_else(|| self.terminal_frame(id).map(|frame| frame.shell.clone()));
            return terminal_pane_status(name);
        }
        file_pane_status(&buf, self.live_cwd().as_deref())
    }

    fn display_path(&self, abs_path: &str) -> String {
        file_pane_status(abs_path, self.live_cwd().as_deref()).display_path
    }

    fn start_file_search(&self, wake: WakeFn) -> FileSearch {
        let (search, end) = self.next_search();
        let state = Arc::new(RwLock::new(FileSearchState::seeded(Vec::new())));
        self.shared
            .mirrors
            .lock()
            .add_file(search, state.clone(), wake);
        self.op(Call::StartFileSearch { search });
        FileSearch::with_end(state, Arc::new(AtomicBool::new(false)), end)
    }

    fn start_search(&self, opts: SearchOptions, wake: WakeFn) -> SearchSession {
        let (search, end) = self.next_search();
        let handles = SearchHandles::new(SearchState::new());
        self.shared
            .mirrors
            .lock()
            .add_content(search, handles.state.clone(), wake);
        self.op(Call::StartSearch { search, opts });
        SearchSession::with_end(handles, end)
    }

    fn resize(&self, cols: u16, rows: u16) {
        let hold = |sizes: &mut Sizes| sizes.screen = Some((cols, rows));
        self.hold_size(hold, Call::Resize { cols, rows });
    }

    fn resize_grid(&self, grid: u64, cols: u16, rows: u16) {
        let hold = |sizes: &mut Sizes| {
            sizes.grids.insert(grid, (cols, rows));
        };
        self.hold_size(hold, Call::ResizeGrid { grid, cols, rows });
    }

    fn open_terminal(
        &self,
        target: TerminalTarget,
        command: Option<TerminalCommand>,
    ) -> Option<TerminalId> {
        self.request(
            "open_terminal",
            Call::OpenTerminal { target, command },
            None,
        )
    }

    fn bind_terminal(&self, id: TerminalId, target: TerminalTarget) -> bool {
        self.request("bind_terminal", Call::BindTerminal { id, target }, false)
    }

    fn queue_bind_terminal(&self, id: TerminalId, target: TerminalTarget) -> bool {
        let call = Call::QueueBindTerminal { id, target };
        self.request("queue_bind_terminal", call, false)
    }

    fn show_terminal(&self, id: TerminalId) -> bool {
        self.request("show_terminal", Call::ShowTerminal { id }, false)
    }

    fn rename_terminal(&self, id: TerminalId, name: &str) -> bool {
        self.request(
            "rename_terminal",
            Call::RenameTerminal {
                id,
                name: name.to_owned(),
            },
            false,
        )
    }

    fn new_terminal(&self) {
        self.op(Call::NewTerminal);
    }

    fn terminal_list(&self) -> Vec<TerminalInfo> {
        self.request("terminal_list", Call::TerminalList, Vec::new())
    }

    fn set_session_id(&self, id: SessionId) {
        if let Some(server) = &self.server {
            server.set_terminal_session(id);
        }
    }

    fn session_id(&self) -> Option<SessionId> {
        match &self.server {
            Some(server) => server.terminal_session(),
            None => Some(self.hello().session),
        }
    }

    fn terminal_cwd(&self, id: TerminalId) -> Option<PathBuf> {
        self.request("terminal_cwd", Call::TerminalCwd { id }, None)
    }

    fn terminal_frame(&self, id: TerminalId) -> Option<Arc<TerminalFrame>> {
        self.shared.frames.lock().get(&id).cloned()
    }

    fn terminal_key(&self, id: TerminalId, key: KeyEvent) {
        self.op(Call::TerminalKey { id, key });
    }

    fn terminal_text(&self, id: TerminalId, text: &str) {
        self.op(Call::TerminalText {
            id,
            text: text.to_owned(),
        });
    }

    fn terminal_paste(&self, id: TerminalId, text: &str) {
        self.op(Call::TerminalPaste {
            id,
            text: text.to_owned(),
        });
    }

    fn terminal_mouse(&self, id: TerminalId, event: TerminalMouseEvent) {
        let (cell_w_px, cell_h_px) = self.cell_px(id);
        self.op(Call::TerminalMouse {
            id,
            event,
            cell_w_px,
            cell_h_px,
        });
    }

    fn terminal_scroll(&self, id: TerminalId, event: TerminalScrollEvent) {
        let cell = self.cell_px(id);
        self.op(Call::TerminalScroll {
            id,
            event,
            cell_w_px: cell.0,
            cell_h_px: cell.1,
        });
    }

    fn terminal_scroll_to(&self, id: TerminalId, offset: u64) {
        self.op(Call::TerminalScrollTo { id, offset });
    }

    fn terminal_focus(&self, id: TerminalId, gained: bool) {
        self.op(Call::TerminalFocus { id, gained });
    }

    fn set_terminal_shown(&self, id: TerminalId, shown: bool) {
        self.op(Call::SetTerminalShown { id, shown });
    }

    fn resize_terminal(
        &self,
        id: TerminalId,
        cols: u16,
        rows: u16,
        cell_w_px: u32,
        cell_h_px: u32,
    ) {
        // As core does: a zero size is ignored, and a zero cell size keeps the previous one.
        let hold = |sizes: &mut Sizes| {
            if cols == 0 || rows == 0 {
                return;
            }
            let mut cell = (cell_w_px, cell_h_px);
            if cell_w_px == 0 || cell_h_px == 0 {
                if let Some(&(_, _, w, h)) = sizes.terminals.get(&id) {
                    cell = (w, h);
                }
            }
            sizes.terminals.insert(id, (cols, rows, cell.0, cell.1));
        };
        let call = Call::ResizeTerminal {
            id,
            cols,
            rows,
            cell_w_px,
            cell_h_px,
        };
        self.hold_size(hold, call);
    }

    fn close_terminal(&self, id: TerminalId) {
        self.op(Call::CloseTerminal { id });
    }

    fn live_terminals(&self) -> Vec<TerminalId> {
        self.state(|s| s.live_terminals.clone())
    }

    fn terminal_selection_text(&self, id: TerminalId) -> Option<String> {
        let call = Call::TerminalSelectionText { id };
        self.request("terminal_selection_text", call, None)
    }

    fn shutdown(self) -> Result<(), CoreError> {
        self.finish(|client| {
            if let Err(e) = client.send(&ClientMessage::End(End { force: true })) {
                tracing::debug!("the session's end was not sent: {e}");
            }
        });
        Ok(())
    }

    fn kill(self) {
        self.finish(|client| client.request_unit("kill", Call::Kill));
    }

    fn liveness(&self) -> Liveness {
        if *self.shared.dead.lock() {
            return Liveness::Dead;
        }
        self.state(|s| s.liveness)
    }

    fn open_files(&self) -> Option<TabFiles> {
        self.read_snapshot().open_files.clone()
    }

    fn may_auto_restart(&self) -> bool {
        self.request("may_auto_restart", Call::MayAutoRestart, false)
    }

    fn restart_nvim(&self) -> Result<bool, CoreError> {
        let answer = self
            .request_value(Call::RestartNvim)
            .and_then(from_value::<Result<bool, String>>);
        match answer {
            Ok(Ok(restarted)) => Ok(restarted),
            Ok(Err(e)) => Err(CoreError::Session(SessionError::Remote(e))),
            Err(e) => Err(CoreError::Session(e)),
        }
    }

    fn sync_panes(&self) -> bool {
        let version = self.shared.state.lock().layout.version;
        self.layout_seen.swap(version, Ordering::SeqCst) != version
    }

    fn pane_layout(&self) -> Arc<PaneLayout> {
        self.shared.state.lock().layout.clone()
    }

    fn pane_op(&self, op: PaneOp) {
        match op {
            PaneOp::SetArea { cols, rows } => {
                self.hold_size(|sizes| sizes.area = Some((cols, rows)), Call::PaneOp { op })
            }
            PaneOp::Resize { .. } | PaneOp::ResizeDrawer(_) => self.echo(op),
            op => self.request_unit("pane_op", Call::PaneOp { op }),
        }
    }

    fn restore_panes(&self, content: &TabContent) {
        let call = Call::RestorePanes {
            content: content.clone(),
        };
        self.request_unit("restore_panes", call);
    }

    fn place_file(&self, path: PathBuf, at: Option<(u64, u64)>, wait: Option<OpenWait>) {
        let wait = wait.map(|wait| self.hold_wait(wait));
        self.request_unit("place_file", Call::PlaceFile { path, at, wait });
    }

    fn other_pane_window(&self, side: OtherSide) -> Option<i64> {
        self.request("other_pane_window", Call::OtherPaneWindow { side }, None)
    }

    fn toggle_edit_in_place(&self) -> EditInPlaceToggle {
        self.request(
            "toggle_edit_in_place",
            Call::ToggleEditInPlace,
            EditInPlaceToggle::default(),
        )
    }

    fn is_edit_in_place_active(&self) -> bool {
        self.request("is_edit_in_place_active", Call::IsEditInPlaceActive, false)
    }

    fn save_tab_to(&self, store: AppStateStore, id: TabId) {
        {
            let mut post = self.shared.store.lock();
            post.target = Some((store, id));
            post.posted = None;
        }
        self.request_unit("save_tab_to", Call::SaveTabTo { id });
        let state = self.state(SessionState::clone);
        self.shared.set_state(state);
    }

    fn seed_tab(&self, tab: Tab) {
        self.request_unit("seed_tab", Call::SeedTab { tab });
    }

    fn set_has_folder(&self, has_folder: bool) {
        self.request_unit("set_has_folder", Call::SetHasFolder { has_folder });
    }

    fn set_sidebar(&self, sidebar: Sidebar) {
        self.request_unit("set_sidebar", Call::SetSidebar { sidebar });
    }

    fn set_preview_scroll(&self, win: i64, scroll: f64) {
        self.op(Call::SetPreviewScroll { win, scroll });
    }

    fn capture_views(&self) {
        self.request_unit("capture_views", Call::CaptureViews);
    }

    fn hold_view(&self, pane: PaneId, held: bool) {
        self.op(Call::HoldView { pane, held });
    }

    fn saved_tab(&self) -> Option<Tab> {
        self.state(|s| s.saved_tab.clone())
    }
}

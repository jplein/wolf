//! The session protocol's messages (`specs/sessions.md`): what a client sends, what a server
//! sends, and their encoding as `[name, body]`.
//!
//! The hello, its answer, `end` and `ended` are frozen across versions
//! (`specs/sessions.md#the-frozen-messages`). Every other message may change with
//! [`PROTOCOL_VERSION`].

use std::path::PathBuf;

use rmpv::Value;
use serde::{Deserialize, Serialize};

use crate::api::WindowCursor;
use crate::app_state::{Sidebar, Tab, TabContent};
use crate::command::Command;
use crate::files::ListChange;
use crate::ids::{SessionId, TabId};
use crate::input::{InputEvent, KeyEvent, MouseEvent, ScrollEvent};
use crate::layout::SplitOrientation;
use crate::liveness::Liveness;
use crate::nav_history::NavHistory;
use crate::pane_model::{OtherSide, PaneId, PaneLayout, PaneOp};
use crate::preview::asset::{image_mime, PreviewAsset};
use crate::rank::MruRanks;
use crate::redraw::Event;
use crate::render::{PreviewBody, Rgb, ScratchWritten, Snapshot, ToastDismissal};
use crate::search::{SearchMatch, SearchOptions};
use crate::session::wire::{from_value, to_value};
use crate::session::SessionError;
use crate::terminal::{
    TerminalCell, TerminalCommand, TerminalCursor, TerminalId, TerminalMouseEvent,
    TerminalScrollEvent, TerminalScrollbar, TerminalTarget,
};

/// The protocol version this build speaks, which a hello carries.
///
/// A change to what a message carries raises it, such as a new [`Command`] variant, which
/// `commands` carries by its variant name, or a field added to the snapshot `attach` carries: a
/// client ends its connection at a message it cannot decode. So does a change to the unit tags
/// of a body a snapshot carries, which a client's page logic reads. A raise also edits the
/// version `frozen_messages_are_the_contracts_bytes` in
/// `crates/wolf-core/tests/session_protocol.rs` pins.
pub const PROTOCOL_VERSION: u32 = 36;

/// A client's hello: its first message on a connection. Frozen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// The client's machine, its host name.
    pub machine: String,
    /// The protocol version the client speaks.
    pub protocol: u32,
    /// The tab the client shows the session in, `None` for no tab.
    pub tab: Option<TabId>,
}

/// One attached client, as a server's hello lists it. Frozen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    /// The client's machine.
    pub machine: String,
    /// The client's tab, `None` for no tab.
    pub tab: Option<TabId>,
}

/// A server's answer to a hello. Frozen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloReply {
    /// The clients attached when it answered.
    pub clients: Vec<ClientInfo>,
    /// The session's configured working directory, canonical.
    pub dir: String,
    /// The program each terminal runs in its foreground other than its shell, by the name its
    /// foreground process group's leader was executed by.
    pub programs: Vec<String>,
    /// The protocol version the server speaks.
    pub protocol: u32,
    /// The session's ID.
    pub session: SessionId,
}

/// A client's request to end the session. Frozen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    /// Whether to end it whatever it holds.
    pub force: bool,
}

/// A server's answer to [`End`]. Frozen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EndReply {
    /// Whether the session ended.
    pub ended: bool,
    /// The running programs that refused the end.
    pub programs: Vec<String>,
    /// Whether an unsaved buffer refused the end.
    pub unsaved: bool,
    /// Whether a Neovim waiting on the user refused the end.
    pub waiting: bool,
}

/// One call of a [`CoreApi`](crate::CoreApi) method the server runs, named for the method, its
/// fields the method's arguments.
///
/// A wait is the client's own id for it, which the server's `wait_ended` names, and a search is
/// the client's own id for it, which the server's `file_search` and `search` name in place of the
/// method's wake. A terminal's mouse and wheel calls, which carry a pointer position, also carry
/// the cell size, in pixels, the client holds for that terminal, `0` when it holds none
/// (`specs/sessions.md#operations`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Call {
    SendInput {
        event: InputEvent,
    },
    SendInputPinned {
        generation: u64,
        event: InputEvent,
    },
    WaitOn {
        path: PathBuf,
        wait: u64,
    },
    EchoError {
        message: String,
    },
    Paste {
        text: String,
    },
    OpenAt {
        path: PathBuf,
        line: u64,
        col: u64,
    },
    SetBackground {
        dark: bool,
    },
    HistoryBack {
        win: i64,
    },
    HistoryForward {
        win: i64,
    },
    HistoryJump {
        win: i64,
        index: usize,
    },
    SwitchBuffer {
        win: i64,
        bufnr: i64,
    },
    SplitPane {
        orientation: SplitOrientation,
    },
    ToggleFullWidth,
    FocusWin {
        win: i64,
    },
    SetWindowCursor {
        win: i64,
        view: WindowCursor,
    },
    ScrollToRow {
        win: i64,
        row: u64,
    },
    SetUiFocus {
        gained: bool,
    },
    SendMouse {
        ev: MouseEvent,
    },
    SendScroll {
        ev: ScrollEvent,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
    ResizeGrid {
        grid: u64,
        cols: u16,
        rows: u16,
    },
    NewTerminal,
    TerminalKey {
        id: TerminalId,
        key: KeyEvent,
    },
    TerminalText {
        id: TerminalId,
        text: String,
    },
    TerminalPaste {
        id: TerminalId,
        text: String,
    },
    TerminalMouse {
        id: TerminalId,
        event: TerminalMouseEvent,
        cell_w_px: u32,
        cell_h_px: u32,
    },
    TerminalScroll {
        id: TerminalId,
        event: TerminalScrollEvent,
        cell_w_px: u32,
        cell_h_px: u32,
    },
    TerminalScrollTo {
        id: TerminalId,
        offset: u64,
    },
    TerminalFocus {
        id: TerminalId,
        gained: bool,
    },
    SetTerminalShown {
        id: TerminalId,
        shown: bool,
    },
    ResizeTerminal {
        id: TerminalId,
        cols: u16,
        rows: u16,
        cell_w_px: u32,
        cell_h_px: u32,
    },
    CloseTerminal {
        id: TerminalId,
    },
    SetPreviewScroll {
        win: i64,
        scroll: f64,
    },
    HoldView {
        pane: PaneId,
        held: bool,
    },
    CopyVisualSelection,
    Ignorecase,
    ListBuffers,
    OpenPreview,
    RequestCloseTab,
    RequestUnsaved,
    ShowUnsaved,
    EditSource,
    PreviewFile {
        win: i64,
        path: String,
    },
    PreviewBuffer {
        win: i64,
        bufnr: i64,
    },
    PreviewInOther {
        target_win: i64,
    },
    EditInOther {
        target_win: i64,
    },
    OpenSplitLeft {
        path: PathBuf,
    },
    RebuildLayout {
        spec_json: String,
    },
    ToggleTerminal,
    OpenTerminal {
        target: TerminalTarget,
        command: Option<TerminalCommand>,
    },
    BindTerminal {
        id: TerminalId,
        target: TerminalTarget,
    },
    QueueBindTerminal {
        id: TerminalId,
        target: TerminalTarget,
    },
    ShowTerminal {
        id: TerminalId,
    },
    RenameTerminal {
        id: TerminalId,
        name: String,
    },
    TerminalList,
    TerminalCwd {
        id: TerminalId,
    },
    TerminalSelectionText {
        id: TerminalId,
    },
    MayAutoRestart,
    RestartNvim,
    PaneOp {
        op: PaneOp,
    },
    RestorePanes {
        content: TabContent,
    },
    PlaceFile {
        path: PathBuf,
        at: Option<(u64, u64)>,
        wait: Option<u64>,
    },
    OtherPaneWindow {
        side: OtherSide,
    },
    ToggleEditInPlace,
    IsEditInPlaceActive,
    SaveTabTo {
        id: TabId,
    },
    SeedTab {
        tab: Tab,
    },
    SetHasFolder {
        has_folder: bool,
    },
    SetSidebar {
        sidebar: Sidebar,
    },
    CaptureViews,
    Kill,
    StartFileSearch {
        search: u64,
    },
    StartSearch {
        search: u64,
        opts: SearchOptions,
    },
    MruRecent,
    PreviewAsset {
        win: i64,
        uri: String,
    },
}

/// How the server takes a [`Call`] from an attached client that is not the driver
/// (`specs/sessions.md#the-driver`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DriverRole {
    /// Input: the client becomes the driver before the call applies.
    Input,
    /// A size, the appearance or a page's view: dropped.
    DriverOnly,
    /// Anything else: applied, claiming nothing.
    Other,
}

impl Call {
    /// The call's [`DriverRole`]. The match is exhaustive, so a new variant does not compile
    /// until it is classed.
    pub(crate) fn driver_role(&self) -> DriverRole {
        match self {
            Self::SendInput { event } | Self::SendInputPinned { event, .. } => input_role(event),
            Self::Paste { .. } => DriverRole::Input,
            Self::SendMouse { .. } => DriverRole::Input,
            Self::SendScroll { .. } => DriverRole::Input,
            Self::TerminalKey { .. } => DriverRole::Input,
            Self::TerminalText { .. } => DriverRole::Input,
            Self::TerminalPaste { .. } => DriverRole::Input,
            Self::TerminalMouse { .. } => DriverRole::Input,
            Self::TerminalScroll { .. } => DriverRole::Input,
            Self::ScrollToRow { .. } => DriverRole::Input,
            Self::TerminalScrollTo { .. } => DriverRole::Input,
            Self::Resize { .. } => DriverRole::DriverOnly,
            Self::ResizeGrid { .. } => DriverRole::DriverOnly,
            Self::ResizeTerminal { .. } => DriverRole::DriverOnly,
            Self::SetBackground { .. } => DriverRole::DriverOnly,
            Self::PaneOp {
                op: PaneOp::SetArea { .. },
            } => DriverRole::DriverOnly,
            Self::WaitOn { .. }
            | Self::EchoError { .. }
            | Self::OpenAt { .. }
            | Self::HistoryBack { .. }
            | Self::HistoryForward { .. }
            | Self::HistoryJump { .. }
            | Self::SwitchBuffer { .. }
            | Self::SplitPane { .. }
            | Self::ToggleFullWidth
            | Self::FocusWin { .. }
            | Self::SetWindowCursor { .. }
            | Self::SetUiFocus { .. }
            | Self::NewTerminal
            | Self::TerminalFocus { .. }
            | Self::SetTerminalShown { .. }
            | Self::CloseTerminal { .. }
            | Self::SetPreviewScroll { .. }
            | Self::HoldView { .. }
            | Self::CopyVisualSelection
            | Self::Ignorecase
            | Self::ListBuffers
            | Self::OpenPreview
            | Self::RequestCloseTab
            | Self::RequestUnsaved
            | Self::ShowUnsaved
            | Self::EditSource
            | Self::PreviewFile { .. }
            | Self::PreviewBuffer { .. }
            | Self::PreviewInOther { .. }
            | Self::EditInOther { .. }
            | Self::OpenSplitLeft { .. }
            | Self::RebuildLayout { .. }
            | Self::ToggleTerminal
            | Self::OpenTerminal { .. }
            | Self::BindTerminal { .. }
            | Self::QueueBindTerminal { .. }
            | Self::ShowTerminal { .. }
            | Self::RenameTerminal { .. }
            | Self::TerminalList
            | Self::TerminalCwd { .. }
            | Self::TerminalSelectionText { .. }
            | Self::MayAutoRestart
            | Self::RestartNvim
            | Self::PaneOp { .. }
            | Self::RestorePanes { .. }
            | Self::PlaceFile { .. }
            | Self::OtherPaneWindow { .. }
            | Self::ToggleEditInPlace
            | Self::IsEditInPlaceActive
            | Self::SaveTabTo { .. }
            | Self::SeedTab { .. }
            | Self::SetHasFolder { .. }
            | Self::SetSidebar { .. }
            | Self::CaptureViews
            | Self::Kill
            | Self::StartFileSearch { .. }
            | Self::StartSearch { .. }
            | Self::MruRecent
            | Self::PreviewAsset { .. } => DriverRole::Other,
        }
    }
}

/// The [`DriverRole`] of a `send_input` of `event`: typing is input, a resize, the appearance
/// and a page's view are the driver's, since a page sends its view with no act of the user's.
fn input_role(event: &InputEvent) -> DriverRole {
    if event.is_typing() {
        return DriverRole::Input;
    }
    match event {
        InputEvent::Resize { .. }
        | InputEvent::ResizeGrid { .. }
        | InputEvent::SetBackground { .. } => DriverRole::DriverOnly,
        InputEvent::PageView { .. } => DriverRole::DriverOnly,
        _ => DriverRole::Other,
    }
}

/// The offset basis of the 64-bit `FNV-1a` hash [`digest`] takes.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// The prime of the 64-bit `FNV-1a` hash [`digest`] takes.
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// The hash a `digest` carries (`specs/sessions.md#divergence`): the 64-bit `FNV-1a` hash of the
/// JSON of `fold`, then of `published`, each without `generation`, as one running hash.
pub(crate) fn digest(fold: &Snapshot, published: &Snapshot) -> u64 {
    [fold, published]
        .into_iter()
        .flat_map(digest_bytes)
        .fold(FNV_OFFSET, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
        })
}

/// The JSON [`digest`] hashes of `snapshot`, its map keys in order; empty, logged, when it does
/// not serialize.
fn digest_bytes(snapshot: &Snapshot) -> Vec<u8> {
    let mut value = match serde_json::to_value(snapshot) {
        Ok(value) => value,
        Err(e) => {
            tracing::warn!("a snapshot did not serialize for a digest: {e}");
            return Vec::new();
        }
    };
    if let serde_json::Value::Object(map) = &mut value {
        map.remove("generation");
    }
    serde_json::to_vec(&value).unwrap_or_default()
}

/// A message a client sends.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientMessage {
    /// `hello`, the first message on a connection.
    Hello(Hello),
    /// `end`, which ends the session.
    End(End),
    /// `drive`, which makes the client the session's driver.
    Drive,
    /// `describe`, on a connection that attached nothing: asks whether the session has unsaved
    /// changes, which `described` answers.
    Describe,
    /// `open`, on a connection that attached nothing: opens `path` in the session's panes,
    /// which `opened` answers, then, when `wait`, the wait's `wait_ended` of id `0`.
    Open {
        /// The file, absolute.
        path: PathBuf,
        /// Whether the client waits for the file's buffer to close.
        wait: bool,
    },
    /// `op`: an ordered call with no reply.
    Op(Call),
    /// `request`: a call answered by the `reply` of the same `id`.
    Request {
        /// The client's id for the request.
        id: u64,
        /// The call.
        call: Call,
    },
    /// `end_search`: ends the search the client started under `search`.
    EndSearch {
        /// The client's id for the search.
        search: u64,
    },
    /// `resync`: asks a `resync` for this client alone, as one that disagrees with a `digest`
    /// does.
    Resync,
}

/// The body of `open`.
#[derive(Serialize, Deserialize)]
struct OpenBody {
    path: PathBuf,
    wait: bool,
}

/// The body of `end_search`.
#[derive(Serialize, Deserialize)]
struct EndSearchBody {
    search: u64,
}

/// The body of a `request`, as it is sent.
#[derive(Serialize)]
struct RequestOut<'a> {
    id: u64,
    call: &'a Call,
}

/// The body of a `request`, as it is read.
#[derive(Deserialize)]
struct RequestIn {
    id: u64,
    call: Call,
}

impl ClientMessage {
    /// The message as `[name, body]`.
    ///
    /// # Errors
    ///
    /// [`SessionError::Protocol`] when a field does not serialize.
    pub fn encode(&self) -> Result<Value, SessionError> {
        let (name, body) = match self {
            Self::Hello(hello) => ("hello", to_value(hello)?),
            Self::End(end) => ("end", to_value(end)?),
            Self::Drive => ("drive", Value::Nil),
            Self::Describe => ("describe", Value::Nil),
            Self::Open { path, wait } => (
                "open",
                to_value(&OpenBody {
                    path: path.clone(),
                    wait: *wait,
                })?,
            ),
            Self::Op(call) => ("op", to_value(call)?),
            Self::Request { id, call } => ("request", to_value(&RequestOut { id: *id, call })?),
            Self::EndSearch { search } => {
                ("end_search", to_value(&EndSearchBody { search: *search })?)
            }
            Self::Resync => ("resync", Value::Nil),
        };
        Ok(message(name, body))
    }

    /// The message `value` holds.
    ///
    /// # Errors
    ///
    /// [`SessionError::Protocol`] for a value that is not `[name, body]`, an unknown name, or a
    /// body that does not decode.
    pub fn decode(value: Value) -> Result<Self, SessionError> {
        let (name, body) = split(value)?;
        Ok(match name.as_str() {
            "hello" => Self::Hello(from_value(body)?),
            "end" => Self::End(from_value(body)?),
            "drive" => Self::Drive,
            "describe" => Self::Describe,
            "open" => {
                let OpenBody { path, wait } = from_value(body)?;
                Self::Open { path, wait }
            }
            "op" => Self::Op(from_value(body)?),
            "request" => {
                let RequestIn { id, call } = from_value(body)?;
                Self::Request { id, call }
            }
            "end_search" => {
                let EndSearchBody { search } = from_value(body)?;
                Self::EndSearch { search }
            }
            "resync" => Self::Resync,
            other => return Err(unknown(other)),
        })
    }
}

/// The session state a server replaces whole on each change (`specs/sessions.md#session-state`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    /// The core's [`Liveness`].
    pub liveness: Liveness,
    /// The core's restart generation.
    pub restart_generation: u64,
    /// The pane layout last published.
    pub pane_layout: PaneLayout,
    /// The drawer's terminal.
    pub drawer_terminal: Option<TerminalId>,
    /// The running terminals, ascending.
    pub live_terminals: Vec<TerminalId>,
    /// Each running terminal's name, ascending by id.
    pub terminal_names: Vec<(TerminalId, String)>,
    /// Every pane's navigation history.
    pub nav_history: NavHistory,
    /// The tab the core last captured, under the ID the client gave it.
    pub saved_tab: Option<Tab>,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            liveness: Liveness::Alive,
            restart_generation: 0,
            pane_layout: PaneLayout::default(),
            drawer_terminal: None,
            live_terminals: Vec::new(),
            terminal_names: Vec::new(),
            nav_history: NavHistory::default(),
            saved_tab: None,
        }
    }
}

/// What a client starts from, at attach and at a resync: the server's fold state and published
/// snapshot, taken between two notifications.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attach {
    /// The redraw fold's state.
    pub fold: Snapshot,
    /// The published snapshot.
    pub published: Snapshot,
    /// The width a respawn reset starts the fold and the snapshot over at.
    pub cols: usize,
    /// The height a respawn reset starts them over at.
    pub rows: usize,
    /// Neovim's tracked working directory, `None` before Neovim reported one.
    pub cwd: Option<PathBuf>,
    /// The session state.
    pub state: SessionState,
}

/// The event of an [`EditorRecord`].
#[derive(Clone, Debug, PartialEq)]
pub enum RecordedEvent {
    /// A `redraw` notification's arguments, as Neovim sent them.
    Redraw(Vec<Value>),
    /// Any other notification, decoded.
    Decoded(Event),
}

/// One notification the server's fold applied, with what its catch-up and publish took.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorRecord {
    /// The notification.
    pub event: RecordedEvent,
    /// Whether a respawn reset preceded it.
    pub reset_before: bool,
    /// The toast dismissal the fold took before it.
    pub dismissal_before: Option<ToastDismissal>,
    /// The toast dismissal the publish took under its lock.
    pub dismissal_at_publish: Option<ToastDismissal>,
}

/// A change made to the published snapshot outside the fold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Published {
    /// A toast dismissal.
    Dismissal(ToastDismissal),
    /// A respawn reset.
    Reset,
    /// A preview body pushed for `source_bufnr`, keeping only the bodies of `kept`.
    PreviewBody {
        /// The source buffer.
        source_bufnr: i64,
        /// The body.
        body: PreviewBody,
        /// The sources whose bodies stay.
        kept: Vec<i64>,
    },
    /// Neovim took the unit table of `source_bufnr`'s body `version`.
    UnitTable {
        /// The source buffer.
        source_bufnr: i64,
        /// The [`PreviewBody::version`] of the body whose table Neovim took.
        version: u64,
    },
    /// Core's last write of `source_bufnr`'s preview scratch, `None` when it took no text.
    ScratchWritten {
        /// The source buffer.
        source_bufnr: i64,
        /// The write's record.
        written: Option<ScratchWritten>,
    },
}

/// A terminal frame's fields but its rows, with the rows that changed since the last frame of
/// the session the client was sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameDelta {
    /// The session.
    pub id: TerminalId,
    /// The frame's version.
    pub version: u64,
    /// The width.
    pub cols: u16,
    /// The height.
    pub rows: u16,
    /// Per row, the frame version at which it last changed.
    pub row_versions: Vec<u64>,
    /// The cursor.
    pub cursor: Option<TerminalCursor>,
    /// The default foreground.
    pub default_fg: Rgb,
    /// The default background.
    pub default_bg: Rgb,
    /// The cursor's colour.
    pub cursor_color: Option<Rgb>,
    /// Per row, the selected columns.
    pub selection: Vec<Option<(u16, u16)>>,
    /// The scrollable area.
    pub scrollbar: TerminalScrollbar,
    /// Whether the program tracks the mouse.
    pub mouse_tracking: bool,
    /// The title.
    pub title: String,
    /// The shell's last reported directory.
    pub pwd: Option<PathBuf>,
    /// The program's basename.
    pub shell: String,
    /// The exit code.
    pub exited: Option<i32>,
    /// The rows that changed, each with its cells.
    pub changed: Vec<(u16, Vec<TerminalCell>)>,
}

/// What a file search the client started changed since the last update it was sent
/// (`specs/sessions.md#searches`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileSearchUpdate {
    /// The client's id for the search.
    pub search: u64,
    /// The changes to the search's list, in order, each to the list the one before it left.
    pub changes: Vec<ListChange>,
    /// Whether the next `file_search` of this search goes on with this update: the client holds
    /// these changes and applies them with that one's, so no reader sees part of an update.
    pub more: bool,
    /// Whether the walk has finished.
    pub complete: bool,
    /// Whether the walk stopped at a cap.
    pub truncated: bool,
    /// The ranks of the recently-opened entries, by index into the entries the client holds
    /// once it applies this update, when they differ from those last sent; `None` leaves them.
    pub ranks: Option<MruRanks>,
}

/// What a content search the client started holds past what was last sent of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchUpdate {
    /// The client's id for the search.
    pub search: u64,
    /// The matches past those last sent.
    pub matches: Vec<SearchMatch>,
    /// Whether `rg` has finished.
    pub complete: bool,
    /// Whether `rg` was stopped at the match cap.
    pub truncated: bool,
    /// The search's error, when it failed.
    pub error: Option<String>,
}

/// A message a server sends.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerMessage {
    /// `hello`, the answer to a hello.
    Hello(HelloReply),
    /// `ended`, the answer to `end`.
    Ended(EndReply),
    /// `attach`, after the answer to a hello of the server's version.
    Attach(Box<Attach>),
    /// `resync`, which replaces what a client folded.
    Resync(Box<Attach>),
    /// `editor`: one notification the fold applied.
    Editor(EditorRecord),
    /// `published`: a change to the published snapshot outside the fold.
    Published(Published),
    /// `state`: the session state, whole.
    State(Box<SessionState>),
    /// `frame`: a terminal frame.
    Frame(FrameDelta),
    /// `frame_gone`: the session has no frame any more.
    FrameGone(TerminalId),
    /// `commands`: the commands the core queued.
    Commands(Vec<Command>),
    /// `driver`: whether the client is the session's driver.
    Driver(bool),
    /// `digest`: the hash [`digest`] gives of the server's fold state and published snapshot,
    /// at this point of the stream (`specs/sessions.md#divergence`).
    Digest(u64),
    /// `reply`: the answer to the request `id`.
    Reply {
        /// The request's id.
        id: u64,
        /// The method's return value.
        value: Value,
    },
    /// `described`, the answer to `describe`: whether the session has unsaved changes, `None`
    /// when Neovim gave no answer.
    Described {
        /// Whether a buffer is modified.
        unsaved: Option<bool>,
    },
    /// `opened`, the answer to `open` once the file is placed.
    Opened,
    /// `wait_ended`: the client's wait `id` ended with `status`.
    WaitEnded {
        /// The client's wait id.
        id: u64,
        /// The status.
        status: i32,
    },
    /// `file_search`: what a file search the client started changed since the last update.
    FileSearch(FileSearchUpdate),
    /// `search`: what a content search the client started holds past what was last sent.
    Search(SearchUpdate),
}

/// The body of `described`.
#[derive(Serialize, Deserialize)]
struct DescribedBody {
    unsaved: Option<bool>,
}

/// The body of `wait_ended`.
#[derive(Serialize, Deserialize)]
struct WaitEndedBody {
    id: u64,
    status: i32,
}

impl ServerMessage {
    /// The message as `[name, body]`.
    ///
    /// # Errors
    ///
    /// [`SessionError::Protocol`] when a field does not serialize.
    pub fn encode(&self) -> Result<Value, SessionError> {
        let (name, body) = match self {
            Self::Hello(reply) => ("hello", to_value(reply)?),
            Self::Ended(reply) => ("ended", to_value(reply)?),
            Self::Attach(attach) => ("attach", to_value(attach)?),
            Self::Resync(attach) => ("resync", to_value(attach)?),
            Self::Editor(record) => ("editor", record_body(record.clone())?),
            Self::Published(change) => ("published", to_value(change)?),
            Self::State(state) => ("state", to_value(state)?),
            Self::Frame(delta) => ("frame", to_value(delta)?),
            Self::FrameGone(id) => ("frame_gone", to_value(id)?),
            Self::Commands(commands) => ("commands", to_value(commands)?),
            Self::Driver(driver) => ("driver", Value::from(*driver)),
            Self::Digest(digest) => ("digest", Value::from(*digest)),
            Self::Reply { id, value } => (
                "reply",
                Value::Map(vec![
                    (Value::from("id"), Value::from(*id)),
                    (Value::from("value"), value.clone()),
                ]),
            ),
            Self::Described { unsaved } => {
                ("described", to_value(&DescribedBody { unsaved: *unsaved })?)
            }
            Self::Opened => ("opened", Value::Nil),
            Self::WaitEnded { id, status } => (
                "wait_ended",
                to_value(&WaitEndedBody {
                    id: *id,
                    status: *status,
                })?,
            ),
            Self::FileSearch(update) => ("file_search", to_value(update)?),
            Self::Search(update) => ("search", to_value(update)?),
        };
        Ok(message(name, body))
    }

    /// The message `value` holds.
    ///
    /// # Errors
    ///
    /// [`SessionError::Protocol`] for a value that is not `[name, body]`, an unknown name, or a
    /// body that does not decode.
    pub fn decode(value: Value) -> Result<Self, SessionError> {
        let (name, body) = split(value)?;
        Ok(match name.as_str() {
            "hello" => Self::Hello(from_value(body)?),
            "ended" => Self::Ended(from_value(body)?),
            "attach" => Self::Attach(Box::new(from_value(body)?)),
            "resync" => Self::Resync(Box::new(from_value(body)?)),
            "editor" => Self::Editor(decode_record(body)?),
            "published" => Self::Published(from_value(body)?),
            "state" => Self::State(Box::new(from_value(body)?)),
            "frame" => Self::Frame(from_value(body)?),
            "frame_gone" => Self::FrameGone(from_value(body)?),
            "commands" => Self::Commands(from_value(body)?),
            "driver" => Self::Driver(from_value(body)?),
            "digest" => Self::Digest(from_value(body)?),
            "reply" => {
                let mut entries = into_map(body)?;
                let id = take(&mut entries, "id")
                    .and_then(|id| id.as_u64())
                    .ok_or_else(|| SessionError::Protocol("a reply with no id".to_owned()))?;
                let value = take(&mut entries, "value").unwrap_or(Value::Nil);
                Self::Reply { id, value }
            }
            "described" => {
                let DescribedBody { unsaved } = from_value(body)?;
                Self::Described { unsaved }
            }
            "opened" => Self::Opened,
            "wait_ended" => {
                let WaitEndedBody { id, status } = from_value(body)?;
                Self::WaitEnded { id, status }
            }
            "file_search" => Self::FileSearch(from_value(body)?),
            "search" => Self::Search(from_value(body)?),
            other => return Err(unknown(other)),
        })
    }
}

/// The reply to `preview_asset`: nil for no image, else a map of `bytes`, one msgpack binary,
/// then `mime`.
///
/// Built here rather than through [`to_value`], whose JSON tree holds each byte as a number.
#[must_use]
pub fn asset_value(asset: Option<&PreviewAsset>) -> Value {
    match asset {
        None => Value::Nil,
        Some(asset) => Value::Map(vec![
            (Value::from("bytes"), Value::Binary(asset.bytes.clone())),
            (Value::from("mime"), Value::from(asset.mime)),
        ]),
    }
}

/// The image an [`asset_value`] reply holds: `None` for nil, and for any value whose `bytes` is
/// not a binary or whose `mime` names no type a preview serves.
#[must_use]
pub fn asset_of(value: Value) -> Option<PreviewAsset> {
    let Value::Map(mut entries) = value else {
        return None;
    };
    let mime = take(&mut entries, "mime")?;
    let mime = image_mime(mime.as_str()?)?;
    match take(&mut entries, "bytes")? {
        Value::Binary(bytes) => Some(PreviewAsset { mime, bytes }),
        _ => None,
    }
}

/// The `editor` message of `record`, as `[name, body]`, moving its arguments rather than copying
/// them.
pub(crate) fn editor_message(record: EditorRecord) -> Result<Value, SessionError> {
    Ok(message("editor", record_body(record)?))
}

/// An editor record's body: a map whose `event` is `["redraw", arguments]` or
/// `["decoded", event]`.
fn record_body(record: EditorRecord) -> Result<Value, SessionError> {
    let event = match record.event {
        RecordedEvent::Redraw(args) => {
            Value::Array(vec![Value::from("redraw"), Value::Array(args)])
        }
        RecordedEvent::Decoded(event) => {
            Value::Array(vec![Value::from("decoded"), to_value(&event)?])
        }
    };
    Ok(Value::Map(vec![
        (
            Value::from("dismissal_at_publish"),
            to_value(&record.dismissal_at_publish)?,
        ),
        (
            Value::from("dismissal_before"),
            to_value(&record.dismissal_before)?,
        ),
        (Value::from("event"), event),
        (
            Value::from("reset_before"),
            Value::Boolean(record.reset_before),
        ),
    ]))
}

/// The editor record `body` holds.
fn decode_record(body: Value) -> Result<EditorRecord, SessionError> {
    let mut entries = into_map(body)?;
    let event = match take(&mut entries, "event") {
        Some(Value::Array(mut pair)) if pair.len() == 2 => {
            let payload = pair.pop().unwrap_or(Value::Nil);
            match pair.pop().as_ref().and_then(Value::as_str) {
                Some("redraw") => match payload {
                    Value::Array(args) => RecordedEvent::Redraw(args),
                    _ => return Err(SessionError::Protocol("redraw arguments".to_owned())),
                },
                Some("decoded") => RecordedEvent::Decoded(from_value(payload)?),
                _ => return Err(SessionError::Protocol("an unknown record kind".to_owned())),
            }
        }
        _ => return Err(SessionError::Protocol("a record with no event".to_owned())),
    };
    let reset_before = take(&mut entries, "reset_before")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let dismissal = |entries: &mut Vec<(Value, Value)>, key| -> Result<_, SessionError> {
        take(entries, key).map_or(Ok(None), from_value)
    };
    Ok(EditorRecord {
        event,
        reset_before,
        dismissal_before: dismissal(&mut entries, "dismissal_before")?,
        dismissal_at_publish: dismissal(&mut entries, "dismissal_at_publish")?,
    })
}

/// `[name, body]`.
pub(crate) fn message(name: &str, body: Value) -> Value {
    Value::Array(vec![Value::from(name), body])
}

/// The name and body of `[name, body]`.
pub(crate) fn split(value: Value) -> Result<(String, Value), SessionError> {
    let Value::Array(mut pair) = value else {
        return Err(SessionError::Protocol(
            "a message that is not an array".to_owned(),
        ));
    };
    if pair.len() != 2 {
        return Err(SessionError::Protocol(format!(
            "a message of {} elements",
            pair.len()
        )));
    }
    let body = pair.pop().unwrap_or(Value::Nil);
    match pair.pop() {
        Some(Value::String(name)) => name
            .into_str()
            .map(|name| (name, body))
            .ok_or_else(|| SessionError::Protocol("a name that is not UTF-8".to_owned())),
        _ => Err(SessionError::Protocol("a message with no name".to_owned())),
    }
}

/// The entries of a map body.
fn into_map(body: Value) -> Result<Vec<(Value, Value)>, SessionError> {
    match body {
        Value::Map(entries) => Ok(entries),
        _ => Err(SessionError::Protocol(
            "a body that is not a map".to_owned(),
        )),
    }
}

/// Removes and returns the value of `key` in `entries`.
fn take(entries: &mut Vec<(Value, Value)>, key: &str) -> Option<Value> {
    let at = entries.iter().position(|(k, _)| k.as_str() == Some(key))?;
    Some(entries.swap_remove(at).1)
}

/// The error of an unknown message name.
pub(crate) fn unknown(name: &str) -> SessionError {
    SessionError::Protocol(format!("an unknown message {name:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{MouseAction, MouseButton};

    #[test]
    fn a_page_view_is_the_drivers_and_a_page_mouse_is_input() {
        let view = Call::SendInput {
            event: InputEvent::PageView {
                win: 1000,
                view: "null".to_owned(),
            },
        };
        assert_eq!(
            view.driver_role(),
            DriverRole::DriverOnly,
            "a page's view must be dropped from a client that does not drive"
        );
        let mouse = Call::SendInput {
            event: InputEvent::PageMouse {
                win: 1000,
                hit: "null".to_owned(),
                button: MouseButton::Left,
                action: MouseAction::Press,
                clicks: 1,
                ctrl: false,
                shift: false,
                alt: false,
            },
        };
        assert_eq!(
            mouse.driver_role(),
            DriverRole::Input,
            "a page's mouse event must make its sender the driver"
        );
    }
}

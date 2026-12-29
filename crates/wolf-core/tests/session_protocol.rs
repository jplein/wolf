//! Headless tests of the session protocol's encoding (`specs/sessions.md`): every message a client
//! or a server sends survives `encode`, `wire::write_frame`, `wire::read_frame` and `decode`
//! unchanged, an attach's snapshot with a preview's pager, a scratch's write and a body of raw
//! markup among them; an unattached connection's messages carry their contract names; the frozen
//! messages, the broker's hello among them, are the bytes the contract spells out; a frame's length
//! is checked before its body is read; a preview image's reply carries its bytes as a binary; a
//! preview body's parts table survives a round trip and reads as none from a map without it, and
//! its text map survives one and reads as the empty map from a map without it; and a message of an
//! unknown name is an error.
//!
//! No Neovim and no server run: each case builds its messages and reads them back from bytes in
//! memory. The values are chosen where a conversion would lose them: a non-ASCII key and path,
//! `i64::MIN` and `u64::MAX`, a fraction, maps keyed by negative integers, and a redraw
//! notification's raw arguments holding an ext value, a binary and an integer-keyed map.
//!
//! ## Premises
//!
//! - `rmpv`'s encoder writes each value in its most compact msgpack form, which the frozen bytes
//!   of [`frozen_messages_are_the_contracts_bytes`] assume. That case measures it.
//! - A message type's fields, and so its map's keys, are the ones these cases name; a field
//!   another name would make a case fail to compile, not pass.

use std::collections::BTreeSet;
use std::io::{Cursor, ErrorKind};
use std::path::PathBuf;
use std::sync::Arc;

use pulldown_cmark::{Event as MdEvent, Parser, Tag};
use rmpv::Value;
use wolf_core::app_state::{
    Cursor as PaneCursor, Drawer, Layout, Node, Pane, PaneOrientation, PaneRef, Sidebar, Tab,
    TabContent, TabTerminals, TerminalLabel,
};
use wolf_core::files::ListChange;
use wolf_core::markdown::preview_text::{TextMap, TextRange};
use wolf_core::markdown::projection::{PagePoint, SourceRange};
use wolf_core::markdown::raw_text::{RawNode, RawTexts};
use wolf_core::markdown::{
    markdown_options, render_body_with_projection, render_body_with_raw, unit_table, Unit,
};
use wolf_core::preview::asset::PreviewAsset;
use wolf_core::redraw::{Event, WindowReport, WindowShows};
use wolf_core::render::ToastDismissal;
use wolf_core::session::broker::BrokerReply;
use wolf_core::session::protocol::{
    asset_of, asset_value, Attach, Call, ClientInfo, ClientMessage, EditorRecord, End, EndReply,
    FileSearchUpdate, FrameDelta, Hello, HelloReply, Published, RecordedEvent, SearchUpdate,
    ServerMessage, SessionState, PROTOCOL_VERSION,
};
use wolf_core::session::wire;
use wolf_core::{
    Cell, Cmdline, CmdlineChunk, Command, EditMode, FileEntry, Grid, GridFrame, HlAttr,
    InPlaceBodies, InPlaceFrame, InPlaceInfo, InputEvent, Key, KeyEvent, LayoutNode, Liveness,
    MarkdownCursor, Message, MouseAction, MouseButton, MouseEvent, MruRanks, NavHistory, NavTarget,
    OtherSide, PageClick, PageLand, PageScroll, Pager, PagerLand, PagerScroll, PagerSearch,
    PaneBinding, PaneLayout, PaneOp, PreviewBody, PreviewInfo, PreviewTheme, Pum, PumItem,
    RestorePhase, Rgb, RowAt, ScratchWritten, ScrollDirection, ScrollEvent, ScrollRows,
    SearchMatch, SearchOptions, SessionId, Snapshot, SplitOrientation, TabFiles, TabId,
    TerminalCell, TerminalCellWidth, TerminalCommand, TerminalCursor, TerminalCursorStyle,
    TerminalId, TerminalMouseEvent, TerminalMouseKind, TerminalScrollEvent, TerminalScrollbar,
    TerminalTarget, Toast, ToastChunk, WinBuffer, WinInfo, WindowCursor, DRAWER_SHARE,
};

/// A path with a space and non-ASCII letters.
const ODD_PATH: &str = "/tmp/a dir/ünïcode 狼.md";

/// The session id of the frozen server hello.
const FROZEN_SESSION: &str = "0123abcd-0000-4000-8000-00000000beef";

/// [`ODD_PATH`] as a path.
fn odd_path() -> PathBuf {
    PathBuf::from(ODD_PATH)
}

/// `message` through `encode`, a frame written to bytes, the frame read back, and `decode`.
fn client_round_trip(message: &ClientMessage) -> ClientMessage {
    let value = message
        .encode()
        .unwrap_or_else(|e| panic!("{message:?} did not encode: {e:?}"));
    ClientMessage::decode(through_a_frame(&value))
        .unwrap_or_else(|e| panic!("{message:?} did not decode after its round trip: {e:?}"))
}

/// [`client_round_trip`] for a server's message.
fn server_round_trip(message: &ServerMessage) -> ServerMessage {
    let value = message
        .encode()
        .unwrap_or_else(|e| panic!("{message:?} did not encode: {e:?}"));
    ServerMessage::decode(through_a_frame(&value))
        .unwrap_or_else(|e| panic!("{message:?} did not decode after its round trip: {e:?}"))
}

/// `value` written as one frame and read back.
fn through_a_frame(value: &Value) -> Value {
    wire::read_frame(&mut Cursor::new(frame_bytes(value)))
        .unwrap_or_else(|e| panic!("reading back the frame of {value:?} failed: {e}"))
}

/// The bytes of `value`'s frame.
fn frame_bytes(value: &Value) -> Vec<u8> {
    let mut bytes = Vec::new();
    wire::write_frame(&mut bytes, value)
        .unwrap_or_else(|e| panic!("writing the frame of {value:?} failed: {e}"));
    bytes
}

/// A plain key press of `key`.
fn press(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    }
}

/// A tab's content with a vertical split of an edit pane, a preview pane and a named terminal
/// pane, a focused pane, a sidebar, a drawer and the session's terminals, every optional field
/// set.
fn split_content() -> TabContent {
    TabContent {
        root: Some(Node::Layout(Layout {
            orientation: PaneOrientation::Vertical,
            weights: vec![0.25, 0.5, 0.25],
            children: vec![
                Node::Pane(Pane::Edit {
                    path: ODD_PATH.to_owned(),
                    cursor: Some(PaneCursor { line: 7, col: 3 }),
                    top_line: Some(2),
                    in_place: true,
                    theme: PreviewTheme::Manuscript,
                }),
                Node::Pane(Pane::Preview {
                    path: ODD_PATH.to_owned(),
                    scroll: Some(0.25),
                    theme: PreviewTheme::Modern,
                }),
                Node::Pane(Pane::Terminal {
                    path: ODD_PATH.to_owned(),
                    number: Some(u64::MAX),
                    name: Some(" ünï code 狼 ".to_owned()),
                }),
            ],
        })),
        focused: Some(PaneRef::Pane(1)),
        zoomed: None,
        sidebar: Sidebar {
            query: Some("needle".to_owned()),
            ..Sidebar::default()
        },
        drawer: Some(Drawer {
            open: true,
            share: 0.25,
        }),
        terminals: Some(TabTerminals {
            started: u64::MAX,
            drawer: Some(TerminalLabel {
                number: 2,
                name: Some("狼 drawer".to_owned()),
            }),
        }),
    }
}

/// A saved tab of [`split_content`].
fn split_tab() -> Tab {
    Tab {
        id: TabId::random(),
        directory: "/w/ünïcode".to_owned(),
        content: split_content(),
    }
}

/// Every `Call` variant, the ones that hold an option once with `None` and once with `Some`.
fn every_call() -> Vec<Call> {
    let id = TerminalId(u64::MAX);
    let key = KeyEvent {
        key: Key::Char('狼'),
        ctrl: true,
        shift: false,
        alt: true,
        meta: false,
    };
    vec![
        Call::SendInput {
            event: InputEvent::Key(key),
        },
        Call::SendInput {
            event: InputEvent::PageMouse {
                win: i64::MIN,
                hit: r#"{"frame":{"version":1,"first":2,"last":3},"text":{"first":2,"last":3,"offset":4,"top":-0.5,"link":true}} 狼"#.to_owned(),
                button: MouseButton::Right,
                action: MouseAction::Release,
                clicks: u32::MAX,
                ctrl: true,
                shift: false,
                alt: true,
            },
        },
        Call::SendInputPinned {
            generation: u64::MAX,
            event: InputEvent::Open { path: odd_path() },
        },
        Call::WaitOn {
            path: odd_path(),
            wait: u64::MAX,
        },
        Call::EchoError {
            message: "E5108: ünïcode 狼".to_owned(),
        },
        Call::Paste {
            text: "line one\nline 二\n".to_owned(),
        },
        Call::OpenAt {
            path: odd_path(),
            line: 12,
            col: 0,
        },
        Call::SetBackground { dark: true },
        Call::HistoryBack { win: i64::MIN },
        Call::HistoryForward { win: -1 },
        Call::HistoryJump {
            win: 1000,
            index: usize::MAX,
        },
        Call::SwitchBuffer {
            win: 1000,
            bufnr: -3,
        },
        Call::SplitPane {
            orientation: SplitOrientation::Horizontal,
        },
        Call::ToggleFullWidth,
        Call::FocusWin { win: 1001 },
        Call::SetWindowCursor {
            win: 1001,
            view: WindowCursor {
                cursor: PaneCursor { line: 1, col: 9 },
                top_line: 1,
            },
        },
        Call::ScrollToRow {
            win: i64::MIN,
            row: u64::MAX,
        },
        Call::SetUiFocus { gained: false },
        Call::SendMouse {
            ev: MouseEvent {
                button: MouseButton::Middle,
                action: MouseAction::Drag,
                grid: 1000,
                row: 2,
                col: 3,
                ctrl: false,
                shift: true,
                alt: false,
            },
        },
        Call::SendScroll {
            ev: ScrollEvent {
                direction: ScrollDirection::Left,
                grid: 4,
                row: 0,
                col: 7,
            },
        },
        Call::Resize {
            cols: u16::MAX,
            rows: 1,
        },
        Call::ResizeGrid {
            grid: 1000,
            cols: 80,
            rows: 24,
        },
        Call::NewTerminal,
        Call::TerminalKey {
            id,
            key: press(Key::F(12)),
        },
        Call::TerminalText {
            id,
            text: "echo 狼".to_owned(),
        },
        Call::TerminalPaste {
            id,
            text: "a\tb".to_owned(),
        },
        Call::TerminalMouse {
            id,
            event: TerminalMouseEvent {
                kind: TerminalMouseKind::Press,
                button: None,
                x: 0.25,
                y: 12.5,
                shift: false,
                ctrl: true,
                alt: false,
            },
            cell_w_px: u32::MAX,
            cell_h_px: 0,
        },
        Call::TerminalScroll {
            id,
            event: TerminalScrollEvent {
                direction: ScrollDirection::Down,
                lines: 3,
                x: 0.25,
                y: 1.0,
                shift: false,
                ctrl: false,
                alt: true,
            },
            cell_w_px: 0,
            cell_h_px: u32::MAX,
        },
        Call::TerminalScrollTo {
            id,
            offset: u64::MAX,
        },
        Call::TerminalFocus { id, gained: true },
        Call::SetTerminalShown { id, shown: false },
        Call::ResizeTerminal {
            id,
            cols: 100,
            rows: 30,
            cell_w_px: u32::MAX,
            cell_h_px: 17,
        },
        Call::CloseTerminal { id },
        Call::SetPreviewScroll {
            win: -2,
            scroll: 0.25,
        },
        Call::HoldView {
            pane: u64::MAX,
            held: true,
        },
        Call::CopyVisualSelection,
        Call::Ignorecase,
        Call::ListBuffers,
        Call::OpenPreview,
        Call::RequestCloseTab,
        Call::RequestUnsaved,
        Call::ShowUnsaved,
        Call::EditSource,
        Call::PreviewFile {
            win: 0,
            path: ODD_PATH.to_owned(),
        },
        Call::PreviewBuffer { win: 0, bufnr: 5 },
        Call::PreviewInOther { target_win: 0 },
        Call::EditInOther { target_win: 1002 },
        Call::OpenSplitLeft { path: odd_path() },
        Call::RebuildLayout {
            spec_json: r#"{"type":"leaf","path":"ünïcode 狼.md"}"#.to_owned(),
        },
        Call::ToggleTerminal,
        Call::OpenTerminal {
            target: TerminalTarget::Window(0),
            command: None,
        },
        Call::OpenTerminal {
            target: TerminalTarget::Split {
                win: 1000,
                orientation: SplitOrientation::Vertical,
            },
            command: Some(TerminalCommand {
                program: PathBuf::from("/bin/sh"),
                args: vec!["-c".to_owned(), "echo 'ünï code'".to_owned()],
            }),
        },
        Call::BindTerminal {
            id,
            target: TerminalTarget::Window(-1),
        },
        Call::QueueBindTerminal {
            id,
            target: TerminalTarget::Window(1003),
        },
        Call::ShowTerminal { id },
        Call::RenameTerminal {
            id: TerminalId(u64::MAX),
            name: " ünï code 狼 ".to_owned(),
        },
        Call::TerminalList,
        Call::TerminalCwd { id },
        Call::TerminalSelectionText { id },
        Call::MayAutoRestart,
        Call::RestartNvim,
        Call::PaneOp {
            op: PaneOp::Resize {
                path: vec![0, 1],
                boundary: 0,
                fraction: 0.25,
            },
        },
        Call::PaneOp {
            op: PaneOp::ToggleZoom,
        },
        Call::PaneOp {
            op: PaneOp::SetTheme {
                pane: 2,
                theme: PreviewTheme::Manuscript,
            },
        },
        Call::RestorePanes {
            content: split_content(),
        },
        Call::PlaceFile {
            path: odd_path(),
            at: None,
            wait: None,
        },
        Call::PlaceFile {
            path: odd_path(),
            at: Some((u64::MAX, 0)),
            wait: Some(7),
        },
        Call::OtherPaneWindow {
            side: OtherSide::Right,
        },
        Call::ToggleEditInPlace,
        Call::IsEditInPlaceActive,
        Call::SaveTabTo {
            id: TabId::random(),
        },
        Call::SeedTab { tab: split_tab() },
        Call::SetHasFolder { has_folder: true },
        Call::SetSidebar {
            sidebar: Sidebar {
                visible: false,
                use_regex: Some(true),
                ..Sidebar::default()
            },
        },
        Call::CaptureViews,
        Call::Kill,
        Call::StartFileSearch { search: u64::MAX },
        Call::StartSearch {
            search: 0,
            opts: SearchOptions {
                query: "ünï (狼)".to_owned(),
                use_regex: true,
                case_sensitive: false,
                all_files: true,
            },
        },
        Call::MruRecent,
        Call::PreviewAsset {
            win: i64::MIN,
            uri: "wolf-preview:///a%20dir/%C3%BC.png?v=1#top".to_owned(),
        },
    ]
}

/// The variant `call` is, by name. Every variant has an arm, so a `Call` variant that
/// [`every_call`] does not build fails to compile here.
fn call_name(call: &Call) -> &'static str {
    match call {
        Call::SendInput { .. } => "SendInput",
        Call::SendInputPinned { .. } => "SendInputPinned",
        Call::WaitOn { .. } => "WaitOn",
        Call::EchoError { .. } => "EchoError",
        Call::Paste { .. } => "Paste",
        Call::OpenAt { .. } => "OpenAt",
        Call::SetBackground { .. } => "SetBackground",
        Call::HistoryBack { .. } => "HistoryBack",
        Call::HistoryForward { .. } => "HistoryForward",
        Call::HistoryJump { .. } => "HistoryJump",
        Call::SwitchBuffer { .. } => "SwitchBuffer",
        Call::SplitPane { .. } => "SplitPane",
        Call::ToggleFullWidth => "ToggleFullWidth",
        Call::FocusWin { .. } => "FocusWin",
        Call::SetWindowCursor { .. } => "SetWindowCursor",
        Call::ScrollToRow { .. } => "ScrollToRow",
        Call::SetUiFocus { .. } => "SetUiFocus",
        Call::SendMouse { .. } => "SendMouse",
        Call::SendScroll { .. } => "SendScroll",
        Call::Resize { .. } => "Resize",
        Call::ResizeGrid { .. } => "ResizeGrid",
        Call::NewTerminal => "NewTerminal",
        Call::TerminalKey { .. } => "TerminalKey",
        Call::TerminalText { .. } => "TerminalText",
        Call::TerminalPaste { .. } => "TerminalPaste",
        Call::TerminalMouse { .. } => "TerminalMouse",
        Call::TerminalScroll { .. } => "TerminalScroll",
        Call::TerminalScrollTo { .. } => "TerminalScrollTo",
        Call::TerminalFocus { .. } => "TerminalFocus",
        Call::SetTerminalShown { .. } => "SetTerminalShown",
        Call::ResizeTerminal { .. } => "ResizeTerminal",
        Call::CloseTerminal { .. } => "CloseTerminal",
        Call::SetPreviewScroll { .. } => "SetPreviewScroll",
        Call::HoldView { .. } => "HoldView",
        Call::CopyVisualSelection => "CopyVisualSelection",
        Call::Ignorecase => "Ignorecase",
        Call::ListBuffers => "ListBuffers",
        Call::OpenPreview => "OpenPreview",
        Call::RequestCloseTab => "RequestCloseTab",
        Call::RequestUnsaved => "RequestUnsaved",
        Call::ShowUnsaved => "ShowUnsaved",
        Call::EditSource => "EditSource",
        Call::PreviewFile { .. } => "PreviewFile",
        Call::PreviewBuffer { .. } => "PreviewBuffer",
        Call::PreviewInOther { .. } => "PreviewInOther",
        Call::EditInOther { .. } => "EditInOther",
        Call::OpenSplitLeft { .. } => "OpenSplitLeft",
        Call::RebuildLayout { .. } => "RebuildLayout",
        Call::ToggleTerminal => "ToggleTerminal",
        Call::OpenTerminal { .. } => "OpenTerminal",
        Call::BindTerminal { .. } => "BindTerminal",
        Call::QueueBindTerminal { .. } => "QueueBindTerminal",
        Call::ShowTerminal { .. } => "ShowTerminal",
        Call::RenameTerminal { .. } => "RenameTerminal",
        Call::TerminalList => "TerminalList",
        Call::TerminalCwd { .. } => "TerminalCwd",
        Call::TerminalSelectionText { .. } => "TerminalSelectionText",
        Call::MayAutoRestart => "MayAutoRestart",
        Call::RestartNvim => "RestartNvim",
        Call::PaneOp { .. } => "PaneOp",
        Call::RestorePanes { .. } => "RestorePanes",
        Call::PlaceFile { .. } => "PlaceFile",
        Call::OtherPaneWindow { .. } => "OtherPaneWindow",
        Call::ToggleEditInPlace => "ToggleEditInPlace",
        Call::IsEditInPlaceActive => "IsEditInPlaceActive",
        Call::SaveTabTo { .. } => "SaveTabTo",
        Call::SeedTab { .. } => "SeedTab",
        Call::SetHasFolder { .. } => "SetHasFolder",
        Call::SetSidebar { .. } => "SetSidebar",
        Call::CaptureViews => "CaptureViews",
        Call::Kill => "Kill",
        Call::StartFileSearch { .. } => "StartFileSearch",
        Call::StartSearch { .. } => "StartSearch",
        Call::MruRecent => "MruRecent",
        Call::PreviewAsset { .. } => "PreviewAsset",
    }
}

/// Every name [`call_name`] gives, so [`every_call`] can be checked against it.
const CALL_NAMES: &[&str] = &[
    "SendInput",
    "SendInputPinned",
    "WaitOn",
    "EchoError",
    "Paste",
    "OpenAt",
    "SetBackground",
    "HistoryBack",
    "HistoryForward",
    "HistoryJump",
    "SwitchBuffer",
    "SplitPane",
    "ToggleFullWidth",
    "FocusWin",
    "SetWindowCursor",
    "ScrollToRow",
    "SetUiFocus",
    "SendMouse",
    "SendScroll",
    "Resize",
    "ResizeGrid",
    "NewTerminal",
    "TerminalKey",
    "TerminalText",
    "TerminalPaste",
    "TerminalMouse",
    "TerminalScroll",
    "TerminalScrollTo",
    "TerminalFocus",
    "SetTerminalShown",
    "ResizeTerminal",
    "CloseTerminal",
    "SetPreviewScroll",
    "HoldView",
    "CopyVisualSelection",
    "Ignorecase",
    "ListBuffers",
    "OpenPreview",
    "RequestCloseTab",
    "RequestUnsaved",
    "ShowUnsaved",
    "EditSource",
    "PreviewFile",
    "PreviewBuffer",
    "PreviewInOther",
    "EditInOther",
    "OpenSplitLeft",
    "RebuildLayout",
    "ToggleTerminal",
    "OpenTerminal",
    "BindTerminal",
    "QueueBindTerminal",
    "ShowTerminal",
    "RenameTerminal",
    "TerminalList",
    "TerminalCwd",
    "TerminalSelectionText",
    "MayAutoRestart",
    "RestartNvim",
    "PaneOp",
    "RestorePanes",
    "PlaceFile",
    "OtherPaneWindow",
    "ToggleEditInPlace",
    "IsEditInPlaceActive",
    "SaveTabTo",
    "SeedTab",
    "SetHasFolder",
    "SetSidebar",
    "CaptureViews",
    "Kill",
    "StartFileSearch",
    "StartSearch",
    "MruRecent",
    "PreviewAsset",
];

/// The unit table [`preview_body`] gives every body: two units, the second ending on the last
/// line a `u32` holds.
const PREVIEW_UNITS: [Unit; 2] = [
    Unit {
        first_line: 1,
        last_line: 2,
    },
    Unit {
        first_line: 3,
        last_line: u32::MAX,
    },
];

/// A unit's field map, as a preview body's `units` holds it.
fn unit_value(unit: Unit) -> Value {
    Value::Map(vec![
        (Value::from("first_line"), Value::from(unit.first_line)),
        (Value::from("last_line"), Value::from(unit.last_line)),
    ])
}

/// A preview body holding [`PREVIEW_UNITS`], built through `wire::from_value` because its
/// highlight epoch is core's own.
fn preview_body(version: u64, html: &str) -> PreviewBody {
    let fields = Value::Map(vec![
        (Value::from("version"), Value::from(version)),
        (Value::from("tick"), Value::from(4)),
        (Value::from("body"), Value::from(html)),
        (Value::from("epoch"), Value::from(2)),
        (
            Value::from("units"),
            Value::Array(PREVIEW_UNITS.into_iter().map(unit_value).collect()),
        ),
    ]);
    let body: PreviewBody = wire::from_value(fields)
        .unwrap_or_else(|e| panic!("a preview body's field map did not convert: {e:?}"));
    assert!(
        body.version == version && &*body.body == html && *body.units == PREVIEW_UNITS,
        "premise: wire::from_value builds the preview body its field map names, units \
         {PREVIEW_UNITS:?} included; got {body:?}. Empty units are the field not read from the \
         map"
    );
    body
}

/// Three raw-markup blocks: one whose page node holds a run of spaces, one whose node, written by a
/// character reference, stands nowhere in its source, and one whose text no page has answered.
const RAW_SOURCE: &str =
    "<div>romeo   sierra</div>\n\n<div>kilo &amp; lima</div>\n\n<div>foxtrot</div>\n";

/// A body of [`RAW_SOURCE`] rendered with the nodes a page answers for its first two blocks, each
/// held under the block's bytes as pulldown-cmark ranges its `HtmlBlock`, and built through
/// `wire::from_value`, as [`preview_body`] is. Its projection asks about the third block and maps
/// the second's text from no byte, and its text map squeezes the first's run of spaces, which the
/// premises below read through the maps' own answers.
fn raw_body(version: u64) -> PreviewBody {
    let blocks: Vec<&str> = Parser::new_ext(RAW_SOURCE, markdown_options())
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, MdEvent::Start(Tag::HtmlBlock)))
        .map(|(_, range)| &RAW_SOURCE[range])
        .collect();
    let [romeo, kilo, _] = blocks[..] else {
        panic!("premise: RAW_SOURCE holds three raw-markup blocks: {blocks:?}");
    };
    let node = |text: &str| RawNode {
        text: text.to_owned(),
        starts_line: true,
        kept: false,
    };
    let mut raw = RawTexts::default();
    raw.insert(romeo, vec![node("romeo   sierra")]);
    raw.insert(kilo, vec![node("kilo & lima")]);
    let rendered = render_body_with_raw(RAW_SOURCE, &[], &raw);
    let units = unit_table(RAW_SOURCE);
    let lima = SourceRange {
        line: 3,
        start: 18,
        end: 22,
    };
    let sierra = TextRange {
        line: 1,
        start: 6,
        end: 12,
    };
    let squeezed: Vec<(u32, u32)> = rendered
        .text
        .map
        .to_page(&units, &[sierra])
        .iter()
        .map(|p| (p.start, p.end))
        .collect();
    assert_eq!(
        (
            rendered.projection.pending(),
            rendered.projection.to_points(&units, &[lima]),
            squeezed
        ),
        (
            &[2_u32][..],
            vec![PagePoint {
                first: 3,
                last: 4,
                offset: 0,
                source_first: 3,
                source_last: 4
            }],
            vec![(8, 14)]
        ),
        "premise: the raw body asks about its third block, maps `lima` to the start of the \
         second's text, which maps from no byte, and maps `sierra` past the first's squeezed \
         spaces, so its pending units, unmapped runs and squeezes are each non-empty; left is \
         each as the maps answer"
    );
    let value = |what: &str, v: Result<Value, _>| {
        v.unwrap_or_else(|e| panic!("a raw body's {what} did not convert to a value: {e:?}"))
    };
    let fields = Value::Map(vec![
        (Value::from("version"), Value::from(version)),
        (Value::from("tick"), Value::from(4)),
        (Value::from("body"), Value::from(rendered.body.as_str())),
        (Value::from("epoch"), Value::from(2)),
        (
            Value::from("units"),
            Value::Array(units.iter().copied().map(unit_value).collect()),
        ),
        (
            Value::from("projection"),
            value("projection", wire::to_value(&rendered.projection)),
        ),
        (
            Value::from("text_map"),
            value("text map", wire::to_value(&rendered.text.map)),
        ),
    ]);
    let body: PreviewBody = wire::from_value(fields)
        .unwrap_or_else(|e| panic!("a raw body's field map did not convert: {e:?}"));
    assert!(
        *body.projection == rendered.projection && *body.text_map == rendered.text.map,
        "premise: wire::from_value builds the raw body with the render's projection and text \
         map; got {body:?}"
    );
    body
}

/// An in-place frame of buffer 8 holding `u64::MAX`, `u32::MAX` and `i32::MIN` among its values.
fn extreme_frame() -> InPlaceFrame {
    InPlaceFrame {
        source_bufnr: 8,
        tick: u64::MAX,
        table_first: 1,
        table_last: u32::MAX,
        first_line: 2,
        last_line: u32::MAX,
        rows: u32::MAX,
        anchor: i32::MIN,
        top_line: u32::MAX,
        skipcol: u32::MAX,
        cut: true,
        act: u64::MAX,
        body_version: u64::MAX,
        scroll: PageScroll {
            seq: u64::MAX,
            cells: i64::MIN,
            align: u64::MAX,
            to: Some(RowAt::Bottom),
        },
        click: PageClick {
            seq: u64::MAX,
            top: -0.015625,
        },
        whole: true,
        land: PageLand {
            seq: u64::MAX,
            row: Some(u32::MAX),
        },
        search: true,
        search_row: Some(u32::MAX),
    }
}

/// A snapshot holding something in every field a front-end reads: the outer grid and grid 1000
/// with a wide and a highlighted cell, a window, a highlight, a toast, an active command line, a
/// visible menu, facets keyed by negative numbers, a preview body and the bodies held for frames.
fn rich_snapshot() -> Snapshot {
    let mut snap = Snapshot::new(80, 24);
    let mut grid = Grid::new(4, 2);
    grid.set_cell(
        0,
        0,
        Cell {
            text: "狼".to_owned(),
            hl_id: 5,
        },
    );
    grid.set_cell(
        1,
        3,
        Cell {
            text: "x".to_owned(),
            hl_id: 0,
        },
    );
    snap.grids.insert(1000, Arc::new(GridFrame::new(grid, 3)));
    snap.windows.insert(
        1000,
        WinInfo {
            grid: 1000,
            win: 1001,
            start_row: 1,
            width: 4,
            height: 2,
            ..WinInfo::default()
        },
    );
    snap.highlights.define(
        5,
        HlAttr {
            fg: Some(Rgb { r: 1, g: 2, b: 3 }),
            bold: true,
            ..HlAttr::default()
        },
    );
    snap.cursor.grid = 1000;
    snap.cursor.col = 2;
    snap.active_win = Some(1001);
    snap.current_file = Some(odd_path());
    snap.buffers.insert(-9, odd_path());
    snap.win_buffers.insert(
        -5,
        WinBuffer {
            bufnr: -6,
            path: Some(odd_path()),
            is_drawer: true,
            terminal: Some(TerminalId(2)),
        },
    );
    snap.full_width.insert(-3, true);
    snap.previews.insert(
        -8,
        PreviewInfo {
            source_bufnr: 8,
            source_path: odd_path(),
            source_full_width: true,
            scratch_bufnr: 12,
        },
    );
    snap.in_place.insert(
        -7,
        InPlaceInfo {
            source_bufnr: 8,
            source_path: odd_path(),
            source_full_width: true,
            cursor: MarkdownCursor {
                line: u32::MAX,
                col: u32::MAX,
            },
        },
    );
    snap.in_place_frames.insert(-7, extreme_frame());
    snap.markdown_ticks.insert(-4, 9);
    snap.scroll_rows.insert(
        -10,
        ScrollRows {
            total: u64::MAX,
            above: u64::MAX,
            height: u64::MAX,
        },
    );
    let body = preview_body(3, "<h1>狼</h1>");
    snap.in_place_bodies.insert(
        8,
        InPlaceBodies {
            marks: 3,
            bodies: vec![body],
        },
    );
    snap.preview_bodies.insert(8, raw_body(4));
    snap.pagers.insert(
        -8,
        Pager {
            scratch_bufnr: 12,
            line: u32::MAX,
            col: u32::MAX,
            lines: u32::MAX,
            follow: u64::MAX,
            scroll: PagerScroll {
                seq: u64::MAX,
                cells: i64::MIN,
                halves: -1,
                pages: i64::MAX,
                align: u64::MAX,
                to: Some(RowAt::Middle),
            },
            search: Some(PagerSearch { back: true }),
            land: PagerLand {
                seq: u64::MAX,
                back: true,
            },
        },
    );
    snap.scratch_writes.insert(
        8,
        ScratchWritten {
            scratch_bufnr: 12,
            tick: u64::MAX,
            version: 4,
        },
    );
    snap.tab_cwd = Some(PathBuf::from("/w/ünïcode"));
    snap.open_files = Some(TabFiles {
        active: Some(odd_path()),
        files: vec![odd_path()],
    });
    snap.cmdline = Cmdline {
        active: true,
        firstc: ":".to_owned(),
        content: vec![CmdlineChunk {
            text: "e Fi".to_owned(),
            attr_id: 5,
        }],
        pos: 4,
        ..Cmdline::default()
    };
    snap.pum = Pum {
        visible: true,
        items: vec![PumItem {
            word: "File A.md".to_owned(),
            ..PumItem::default()
        }],
        selected: -1,
        row: 2,
        col: 3,
        grid: -1,
    };
    snap.toast = Toast {
        visible: true,
        messages: vec![Message {
            kind: "echomsg".to_owned(),
            id: -7,
            lines: vec![vec![ToastChunk {
                text: "hello 狼".to_owned(),
                attr_id: 5,
            }]],
        }],
    };
    snap.seq = 4;
    snap.generation = u64::MAX;
    snap
}

/// A pane layout of two panes side by side, the second a terminal's and active.
fn two_panes() -> PaneLayout {
    PaneLayout {
        version: 5,
        root: Some(LayoutNode::Split {
            orientation: SplitOrientation::Vertical,
            weights: vec![0.25, 0.75],
            children: vec![LayoutNode::Leaf(1), LayoutNode::Leaf(2)],
        }),
        drawer: None,
        drawer_share: DRAWER_SHARE,
        panes: vec![
            PaneBinding {
                id: 1,
                win: 1000,
                grid: Some(4),
                terminal: None,
                theme: Some(PreviewTheme::Manuscript),
                edit_mode: Some(EditMode::InPlace),
            },
            PaneBinding {
                id: 2,
                win: 1001,
                grid: None,
                terminal: Some(TerminalId(3)),
                theme: None,
                edit_mode: None,
            },
        ],
        active: Some(2),
        zoomed: None,
        restore: RestorePhase::Restored,
    }
}

/// A session state of [`two_panes`], a history with entries in two windows, and a saved tab.
fn session_state() -> SessionState {
    let mut nav_history = NavHistory::default();
    nav_history.observe(1000, NavTarget::Edit { path: odd_path() });
    nav_history.observe(1000, NavTarget::Preview { source: odd_path() });
    nav_history.observe(1001, NavTarget::Untitled { bufnr: 4 });
    SessionState {
        liveness: Liveness::NotResponding,
        restart_generation: 2,
        pane_layout: two_panes(),
        drawer_terminal: Some(TerminalId(3)),
        live_terminals: vec![TerminalId(3), TerminalId(u64::MAX)],
        terminal_names: vec![
            (TerminalId(3), "sh (3)".to_owned()),
            (TerminalId(u64::MAX), " ünï code 狼 ".to_owned()),
        ],
        nav_history,
        saved_tab: Some(split_tab()),
    }
}

/// A terminal frame of three rows, with a wide cell and its spacer on row 0.
fn frame_delta() -> FrameDelta {
    let wide = TerminalCell {
        text: "狼".to_owned(),
        fg: Some(Rgb { r: 9, g: 8, b: 7 }),
        bold: true,
        width: TerminalCellWidth::Wide,
        ..TerminalCell::default()
    };
    let spacer = TerminalCell {
        width: TerminalCellWidth::SpacerTail,
        ..TerminalCell::default()
    };
    let plain = TerminalCell {
        text: "$".to_owned(),
        ..TerminalCell::default()
    };
    FrameDelta {
        id: TerminalId(3),
        version: 41,
        cols: 3,
        rows: 3,
        row_versions: vec![41, 12, 41],
        cursor: Some(TerminalCursor {
            col: 1,
            row: 2,
            visible: true,
            blinking: false,
            style: TerminalCursorStyle::Bar,
        }),
        default_fg: Rgb { r: 0, g: 0, b: 0 },
        default_bg: Rgb {
            r: 255,
            g: 255,
            b: 255,
        },
        cursor_color: None,
        selection: vec![None, Some((0, 2)), None],
        scrollbar: TerminalScrollbar {
            total: 100,
            offset: 97,
            len: 3,
        },
        mouse_tracking: true,
        title: "ünï 狼".to_owned(),
        pwd: Some(odd_path()),
        shell: "sh".to_owned(),
        exited: Some(-1),
        changed: vec![
            (0, vec![wide, spacer, plain.clone()]),
            (2, vec![plain.clone(), plain.clone(), plain]),
        ],
    }
}

/// A `redraw` notification's arguments as Neovim sends them: one batch whose `win_pos` names its
/// window by an ext value of type 1, beside a binary and a map keyed by integers.
fn raw_redraw_args() -> Vec<Value> {
    vec![Value::Array(vec![
        Value::Array(vec![
            Value::from("win_pos"),
            Value::Array(vec![
                Value::from(1000),
                Value::Ext(1, vec![0xcd, 0x03, 0xe9]),
                Value::from(0),
                Value::from(0),
                Value::from(4),
                Value::from(2),
            ]),
        ]),
        Value::Array(vec![
            Value::from("wolf_test"),
            Value::Binary(vec![0x00, 0xff, 0x7f]),
            Value::Map(vec![
                (Value::from(1), Value::from("one")),
                (Value::from(-2), Value::from("minus two")),
            ]),
        ]),
    ])]
}

/// Every client message, an `Op` of every `Call` variant among them, survives a round trip.
#[test]
fn every_client_message_round_trips() {
    let calls = every_call();
    let built: BTreeSet<&str> = calls.iter().map(call_name).collect();
    let named: BTreeSet<&str> = CALL_NAMES.iter().copied().collect();
    assert_eq!(
        built, named,
        "every_call must build every Call variant call_name names: the left set is what it \
         builds, the right every name"
    );

    let mut messages = vec![
        ClientMessage::Hello(Hello {
            machine: "ünï-host".to_owned(),
            protocol: PROTOCOL_VERSION,
            tab: Some(TabId::random()),
        }),
        ClientMessage::Hello(Hello {
            machine: String::new(),
            protocol: u32::MAX,
            tab: None,
        }),
        ClientMessage::End(End { force: false }),
        ClientMessage::End(End { force: true }),
        ClientMessage::Drive,
        ClientMessage::Request {
            id: u64::MAX,
            call: Call::ListBuffers,
        },
        ClientMessage::Request {
            id: 0,
            call: Call::HistoryBack { win: i64::MIN },
        },
        ClientMessage::EndSearch { search: u64::MAX },
        ClientMessage::Resync,
        ClientMessage::Op(Call::SendInput {
            event: InputEvent::ScrollToRow {
                win: i64::MIN,
                row: u64::MAX,
            },
        }),
        ClientMessage::Op(Call::SendInput {
            event: InputEvent::RawText {
                win: i64::MIN,
                answer: r#"{"version":1,"blocks":[[3,4,[["ünï 狼",true,false]]]]}"#.to_owned(),
            },
        }),
    ];
    messages.extend(calls.into_iter().map(ClientMessage::Op));

    for message in &messages {
        let back = client_round_trip(message);
        assert_eq!(
            &back, message,
            "a client message must come back from encode, a frame and decode as it was sent; \
             the left is what came back, the right what was sent"
        );
    }
}

/// Every server message, each `Published` and both kinds of editor record, survives a round trip.
#[test]
fn every_server_message_round_trips() {
    let attach = Attach {
        fold: rich_snapshot(),
        published: rich_snapshot(),
        cols: 80,
        rows: 24,
        cwd: Some(PathBuf::from("/w/ünïcode")),
        state: session_state(),
    };
    assert!(
        attach.published.preview_bodies.contains_key(&8)
            && attach.published.in_place_bodies.contains_key(&8)
            && attach.published.in_place.contains_key(&-7)
            && attach.published.in_place_frames.contains_key(&-7)
            && attach.published.grids.contains_key(&1)
            && attach.published.grids.contains_key(&1000)
            && attach
                .published
                .pagers
                .get(&-8)
                .is_some_and(|p| p.search.is_some() && p.land.seq > 0)
            && attach.published.scratch_writes.contains_key(&8),
        "premise: the attach's snapshot holds grids 1 and 1000, an in-place entry, its frame, a \
         preview body of raw markup and the bodies held for frames, a pager with a search line \
         and a landing, and a scratch's write"
    );
    let raw = EditorRecord {
        event: RecordedEvent::Redraw(raw_redraw_args()),
        reset_before: false,
        dismissal_before: None,
        dismissal_at_publish: None,
    };
    let decoded = EditorRecord {
        event: RecordedEvent::Decoded(Event::Windows(vec![
            WindowReport {
                win: 1000,
                full_width: true,
                shows: WindowShows::Buffer(WinBuffer {
                    bufnr: 3,
                    path: Some(odd_path()),
                    is_drawer: false,
                    terminal: None,
                }),
                filetype: "markdown".into(),
                in_place: Some(MarkdownCursor {
                    line: u32::MAX,
                    col: 0,
                }),
            },
            WindowReport {
                win: -1,
                full_width: false,
                shows: WindowShows::Preview(PreviewInfo {
                    source_bufnr: 3,
                    source_path: odd_path(),
                    source_full_width: false,
                    scratch_bufnr: 13,
                }),
                filetype: String::new(),
                in_place: None,
            },
        ])),
        reset_before: true,
        dismissal_before: Some(ToastDismissal::Hidden),
        dismissal_at_publish: Some(ToastDismissal::Cleared),
    };
    let refit = EditorRecord {
        event: RecordedEvent::Decoded(Event::Refit {
            win: i64::MIN,
            frame: extreme_frame(),
        }),
        reset_before: false,
        dismissal_before: None,
        dismissal_at_publish: None,
    };
    let messages = vec![
        ServerMessage::Hello(HelloReply {
            clients: vec![ClientInfo {
                machine: "m".to_owned(),
                tab: Some(TabId::random()),
            }],
            dir: "/w/ünïcode".into(),
            programs: vec!["sh".to_owned(), "vim".to_owned()],
            protocol: PROTOCOL_VERSION,
            session: SessionId::random(),
        }),
        ServerMessage::Ended(EndReply {
            ended: false,
            programs: vec!["sh".to_owned()],
            unsaved: true,
            waiting: true,
        }),
        ServerMessage::Attach(Box::new(attach.clone())),
        ServerMessage::Resync(Box::new(attach)),
        ServerMessage::Editor(raw),
        ServerMessage::Editor(decoded),
        ServerMessage::Editor(refit),
        ServerMessage::Published(Published::Dismissal(ToastDismissal::Hidden)),
        ServerMessage::Published(Published::Dismissal(ToastDismissal::Cleared)),
        ServerMessage::Published(Published::Reset),
        ServerMessage::Published(Published::PreviewBody {
            source_bufnr: -8,
            body: preview_body(u64::MAX, "<p>ünï</p>"),
            kept: vec![-8, 8],
        }),
        ServerMessage::Published(Published::UnitTable {
            source_bufnr: -8,
            version: u64::MAX,
        }),
        ServerMessage::Published(Published::ScratchWritten {
            source_bufnr: -8,
            written: Some(ScratchWritten {
                scratch_bufnr: -9,
                tick: u64::MAX,
                version: u64::MAX - 1,
            }),
        }),
        ServerMessage::Published(Published::ScratchWritten {
            source_bufnr: 8,
            written: None,
        }),
        ServerMessage::State(Box::new(session_state())),
        ServerMessage::Frame(frame_delta()),
        ServerMessage::FrameGone(TerminalId(3)),
        ServerMessage::Commands(vec![Command::CloseTab, Command::NewWindow]),
        ServerMessage::Driver(true),
        ServerMessage::Driver(false),
        ServerMessage::Digest(u64::MAX),
        ServerMessage::Reply {
            id: u64::MAX,
            value: Value::Nil,
        },
        ServerMessage::Reply {
            id: 1,
            value: Value::Map(vec![
                (Value::from("ok"), Value::from(true)),
                (Value::from(-3), Value::from(i64::MIN)),
            ]),
        },
        ServerMessage::WaitEnded {
            id: u64::MAX,
            status: -1,
        },
        ServerMessage::FileSearch(FileSearchUpdate {
            search: u64::MAX,
            changes: vec![
                ListChange {
                    removed: vec![0, usize::MAX],
                    added: vec![
                        FileEntry {
                            path: odd_path(),
                            display: "a dir/ünïcode 狼.md".to_owned(),
                        },
                        FileEntry {
                            path: PathBuf::from("/w/top.md"),
                            display: "top.md".to_owned(),
                        },
                    ],
                },
                ListChange {
                    removed: vec![3],
                    added: Vec::new(),
                },
            ],
            more: true,
            complete: true,
            truncated: true,
            ranks: Some(MruRanks::new([(0, 0)])),
        }),
        ServerMessage::FileSearch(FileSearchUpdate {
            search: 0,
            changes: Vec::new(),
            more: false,
            complete: false,
            truncated: false,
            ranks: None,
        }),
        ServerMessage::Search(SearchUpdate {
            search: 7,
            matches: vec![SearchMatch {
                abs_path: odd_path(),
                rel_path: "a dir/ünïcode 狼.md".to_owned(),
                line_number: u64::MAX,
                column: 3,
                line_text: "a 狼 and a 狼".to_owned(),
                match_ranges: vec![(2, 5), (12, 15)],
            }],
            complete: true,
            truncated: false,
            error: Some("rg exited with status 2: ünï".to_owned()),
        }),
        ServerMessage::Search(SearchUpdate {
            search: u64::MAX,
            matches: Vec::new(),
            complete: false,
            truncated: true,
            error: None,
        }),
    ];

    for message in &messages {
        let back = server_round_trip(message);
        assert_eq!(
            &back, message,
            "a server message must come back from encode, a frame and decode as it was sent; \
             the left is what came back, the right what was sent"
        );
    }
}

/// SX29. A preview image's reply carries its bytes as one msgpack binary beside its MIME type,
/// reads back as the same image after a frame, and reads as no image when it is nil or names a
/// type no preview serves.
#[test]
fn an_asset_reply_carries_its_bytes_as_a_binary() {
    let asset = PreviewAsset {
        mime: "image/png",
        bytes: vec![0, 0x7f, 0x80, 0xff],
    };
    let value = asset_value(Some(&asset));
    let expected = Value::Map(vec![
        (Value::from("bytes"), Value::Binary(asset.bytes.clone())),
        (Value::from("mime"), Value::from("image/png")),
    ]);
    assert_eq!(
        value, expected,
        "an image's reply must be a map of bytes, as one binary, then mime; the left is what \
         asset_value built. An array under bytes is the image encoded a number a byte"
    );
    assert_eq!(
        asset_value(None),
        Value::Nil,
        "no image must be answered as nil"
    );

    assert_eq!(
        asset_of(through_a_frame(&value)),
        Some(asset),
        "the reply read back from a frame must be the image it was built from; the left is what \
         asset_of read"
    );
    let html = Value::Map(vec![
        (Value::from("bytes"), Value::Binary(b"<p>".to_vec())),
        (Value::from("mime"), Value::from("text/html")),
    ]);
    assert_eq!(
        (asset_of(Value::Nil), asset_of(html)),
        (None, None),
        "nil and a reply naming text/html, a type no preview serves, must read as no image, as \
         (nil, text/html)"
    );
}

/// SX3. The messages of an unattached connection are named as `specs/sessions.md`, "Unattached
/// connections", names them, `describe` and `open` from a client and `described` and `opened`
/// from a server, and survive a round trip.
#[test]
fn unattached_messages_round_trip_by_name() {
    let name_of = |value: &Value| match value {
        Value::Array(parts) => parts.first().and_then(Value::as_str).map(str::to_owned),
        _ => None,
    };
    let client = [
        ("describe", ClientMessage::Describe),
        (
            "open",
            ClientMessage::Open {
                path: odd_path(),
                wait: true,
            },
        ),
        (
            "open",
            ClientMessage::Open {
                path: PathBuf::from("/w/f.md"),
                wait: false,
            },
        ),
    ];
    for (name, message) in &client {
        let value = message
            .encode()
            .unwrap_or_else(|e| panic!("{message:?} did not encode: {e:?}"));
        assert_eq!(
            name_of(&value).as_deref(),
            Some(*name),
            "{message:?} must encode as [{name:?}, body]; it encoded as {value:?}"
        );
        assert_eq!(
            &client_round_trip(message),
            message,
            "{message:?} must come back from encode, a frame and decode as it was sent"
        );
    }
    let server = [
        (
            "described",
            ServerMessage::Described {
                unsaved: Some(true),
            },
        ),
        (
            "described",
            ServerMessage::Described {
                unsaved: Some(false),
            },
        ),
        ("described", ServerMessage::Described { unsaved: None }),
        ("opened", ServerMessage::Opened),
    ];
    for (name, message) in &server {
        let value = message
            .encode()
            .unwrap_or_else(|e| panic!("{message:?} did not encode: {e:?}"));
        assert_eq!(
            name_of(&value).as_deref(),
            Some(*name),
            "{message:?} must encode as [{name:?}, body]; it encoded as {value:?}"
        );
        assert_eq!(
            &server_round_trip(message),
            message,
            "{message:?} must come back from encode, a frame and decode as it was sent; \
             Described {{ unsaved: None }} coming back as Some means nil is read as a boolean"
        );
    }
}

/// The frozen messages are the bytes the contract spells out: a client's hello, `end`, `ended`
/// and a server's hello.
#[test]
fn frozen_messages_are_the_contracts_bytes() {
    let hello = ClientMessage::Hello(Hello {
        machine: "m".to_owned(),
        protocol: 1,
        tab: None,
    });
    let hello_bytes = [
        &[0x00, 0x00, 0x00, 0x21][..],
        &[0x92, 0xa5],
        b"hello",
        &[0x83, 0xa7],
        b"machine",
        &[0xa1],
        b"m",
        &[0xa8],
        b"protocol",
        &[0x01, 0xa3],
        b"tab",
        &[0xc0],
    ]
    .concat();

    let end = ClientMessage::End(End { force: true });
    let end_bytes = [
        &[0x00, 0x00, 0x00, 0x0d][..],
        &[0x92, 0xa3],
        b"end",
        &[0x81, 0xa5],
        b"force",
        &[0xc3],
    ]
    .concat();

    let ended = ServerMessage::Ended(EndReply {
        ended: true,
        programs: Vec::new(),
        unsaved: false,
        waiting: false,
    });
    let ended_bytes = [
        &[0x00, 0x00, 0x00, 0x2b][..],
        &[0x92, 0xa5],
        b"ended",
        &[0x84, 0xa5],
        b"ended",
        &[0xc3, 0xa8],
        b"programs",
        &[0x90, 0xa7],
        b"unsaved",
        &[0xc2, 0xa7],
        b"waiting",
        &[0xc2],
    ]
    .concat();

    let session = SessionId::parse(FROZEN_SESSION).expect("the frozen session id parses");
    let server_hello = ServerMessage::Hello(HelloReply {
        clients: vec![ClientInfo {
            machine: "m".to_owned(),
            tab: None,
        }],
        dir: "/d".into(),
        programs: vec!["sh".to_owned()],
        protocol: 1,
        session,
    });
    let server_hello_bytes = [
        &[0x00, 0x00, 0x00, 0x6d][..],
        &[0x92, 0xa5],
        b"hello",
        &[0x85, 0xa7],
        b"clients",
        &[0x91, 0x82, 0xa7],
        b"machine",
        &[0xa1],
        b"m",
        &[0xa3],
        b"tab",
        &[0xc0, 0xa3],
        b"dir",
        &[0xa2],
        b"/d",
        &[0xa8],
        b"programs",
        &[0x91, 0xa2],
        b"sh",
        &[0xa8],
        b"protocol",
        &[0x01, 0xa7],
        b"session",
        &[0xd9, 0x24],
        FROZEN_SESSION.as_bytes(),
    ]
    .concat();

    assert_eq!(
        PROTOCOL_VERSION, 37,
        "the frozen bytes below are unchanged since protocol 1; another PROTOCOL_VERSION needs no \
         change to them, only to this check"
    );
    let cases = [
        ("the client's hello", client_bytes(&hello), hello_bytes),
        ("end with force true", client_bytes(&end), end_bytes),
        ("ended", server_bytes(&ended), ended_bytes),
        (
            "the server's hello",
            server_bytes(&server_hello),
            server_hello_bytes,
        ),
    ];
    for (what, got, want) in cases {
        assert_eq!(
            got, want,
            "{what} must encode to the frozen bytes, its 4-byte big-endian length then the \
             msgpack array of its name and its map, keys in ascending order; the left is what \
             the encoder wrote. A length that differs alone means the body's size changed; a \
             key that differs, that a field was renamed"
        );
    }
}

/// F-a. The broker's hello, which a client of any version reads, is the bytes the contract spells
/// out.
#[test]
fn the_broker_hello_keeps_its_frozen_bytes() {
    let value = BrokerReply::Hello { protocol: 7 }
        .encode()
        .unwrap_or_else(|e| panic!("the broker hello did not encode: {e:?}"));
    let want = [
        &[0x00, 0x00, 0x00, 0x13][..],
        &[0x92, 0xa6],
        b"broker",
        &[0x81, 0xa8],
        b"protocol",
        &[0x07],
    ]
    .concat();
    assert_eq!(
        frame_bytes(&value),
        want,
        "the broker's hello must encode to the frozen bytes, its 4-byte big-endian length then \
         the msgpack array of the name broker and the map of protocol; the left is what the \
         encoder wrote. A name or key that differs means the frozen message was renamed"
    );
}

/// `message`'s frame bytes.
fn client_bytes(message: &ClientMessage) -> Vec<u8> {
    frame_bytes(
        &message
            .encode()
            .unwrap_or_else(|e| panic!("{message:?} did not encode: {e:?}")),
    )
}

/// `message`'s frame bytes.
fn server_bytes(message: &ServerMessage) -> Vec<u8> {
    frame_bytes(
        &message
            .encode()
            .unwrap_or_else(|e| panic!("{message:?} did not encode: {e:?}")),
    )
}

/// A frame whose length is past `MAX_FRAME` is refused before its body is read, and a frame cut
/// short ends the read.
#[test]
fn read_frame_refuses_an_oversized_length_and_a_short_frame() {
    let over = u32::try_from(wire::MAX_FRAME as u64 + 1)
        .expect("premise: MAX_FRAME + 1 fits the 4-byte length prefix");
    let err = wire::read_frame(&mut Cursor::new(over.to_be_bytes().to_vec()))
        .expect_err("a frame whose length is past MAX_FRAME must not read");
    assert_eq!(
        err.kind(),
        ErrorKind::InvalidData,
        "a length prefix of MAX_FRAME + 1 ({over}) with no body must fail with InvalidData \
         before the body is read; got {err} ({:?}). UnexpectedEof means the reader went on to \
         read, and so to allocate, the body",
        err.kind()
    );

    let mut short = 10u32.to_be_bytes().to_vec();
    short.extend_from_slice(&[0x92, 0xa3, b'e']);
    let err = wire::read_frame(&mut Cursor::new(short))
        .expect_err("a frame of 10 bytes cut after 3 must not read");
    assert_eq!(
        err.kind(),
        ErrorKind::UnexpectedEof,
        "a frame whose body is cut short must fail with UnexpectedEof; got {err} ({:?})",
        err.kind()
    );
}

/// SP1. A preview body whose field map holds a render's parts table reads with that table and
/// comes back from a server's round trip as it was sent, and one whose map has no `parts` reads
/// as a body with no table.
#[test]
fn a_preview_bodys_parts_table_round_trips_and_reads_none_without_it() {
    let rendered = render_body_with_projection("# T\n\nOne.\n", &[]);
    let table = wire::to_value(&rendered.parts)
        .unwrap_or_else(|e| panic!("a parts table did not convert to a value: {e:?}"));
    let fields = Value::Map(vec![
        (Value::from("version"), Value::from(3)),
        (Value::from("tick"), Value::from(4)),
        (Value::from("body"), Value::from(rendered.body.as_str())),
        (Value::from("epoch"), Value::from(2)),
        (Value::from("units"), Value::Array(Vec::new())),
        (Value::from("parts"), table),
    ]);
    let body: PreviewBody = wire::from_value(fields)
        .unwrap_or_else(|e| panic!("a preview body's field map with parts did not convert: {e:?}"));
    assert_eq!(
        body.parts.as_ref().as_ref(),
        Some(&rendered.parts),
        "a body read from a field map holding a render's parts table, left, must carry that \
         table, right; None is the field not read"
    );
    let message = ServerMessage::Published(Published::PreviewBody {
        source_bufnr: 8,
        body,
        kept: vec![8],
    });
    let back = server_round_trip(&message);
    assert_eq!(
        &back, &message,
        "a published body with a parts table must come back from encode, a frame and decode as \
         it was sent; the left is what came back, the right what was sent"
    );
    let bare = preview_body(1, "<p>x</p>");
    assert!(
        bare.parts.is_none(),
        "a body read from a field map with no parts must carry no table; it carries {:?}",
        bare.parts
    );
}

/// SP2. A preview body whose field map holds a render's text map reads with that map and comes
/// back from a server's round trip as it was sent, and one whose map has no `text_map` reads as a
/// body with the empty map.
#[test]
fn a_preview_bodys_text_map_round_trips_and_reads_empty_without_it() {
    let rendered = render_body_with_projection("# T\n\nOne.\n\nTwo\nthree.\n", &[]);
    assert_ne!(
        rendered.text.map,
        TextMap::default(),
        "premise: a render of three blocks of text carries a map that holds their lines, so a \
         body read with the empty map differs from one read with it"
    );
    let map = wire::to_value(&rendered.text.map)
        .unwrap_or_else(|e| panic!("a text map did not convert to a value: {e:?}"));
    let fields = Value::Map(vec![
        (Value::from("version"), Value::from(3)),
        (Value::from("tick"), Value::from(4)),
        (Value::from("body"), Value::from(rendered.body.as_str())),
        (Value::from("epoch"), Value::from(2)),
        (Value::from("units"), Value::Array(Vec::new())),
        (Value::from("text_map"), map),
    ]);
    let body: PreviewBody = wire::from_value(fields).unwrap_or_else(|e| {
        panic!("a preview body's field map with a text map did not convert: {e:?}")
    });
    assert_eq!(
        *body.text_map, rendered.text.map,
        "a body read from a field map holding a render's text map, left, must carry that map, \
         right; the empty map is the field not read"
    );
    let message = ServerMessage::Published(Published::PreviewBody {
        source_bufnr: 8,
        body,
        kept: vec![8],
    });
    let back = server_round_trip(&message);
    assert_eq!(
        &back, &message,
        "a published body with a text map must come back from encode, a frame and decode as it \
         was sent; the left is what came back, the right what was sent"
    );
    let bare = preview_body(1, "<p>x</p>");
    assert_eq!(
        *bare.text_map,
        TextMap::default(),
        "a body read from a field map with no text_map must carry the empty map, right; left is \
         the map it carries"
    );
}

/// A message of an unknown name decodes to an error on either side.
#[test]
fn an_unknown_message_name_is_an_error() {
    let nonsense = || Value::Array(vec![Value::from("nonsense"), Value::Nil]);
    let server = ServerMessage::decode(nonsense());
    assert!(
        server.is_err(),
        "ServerMessage::decode of [\"nonsense\", nil] must return Err; got {server:?}"
    );
    let client = ClientMessage::decode(nonsense());
    assert!(
        client.is_err(),
        "ClientMessage::decode of [\"nonsense\", nil] must return Err; got {client:?}"
    );
}

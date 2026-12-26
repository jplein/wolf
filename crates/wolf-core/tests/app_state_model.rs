//! Headless serde tests of the application-state model, `wolf_core::app_state`, against the
//! JSON shapes of `specs/application-state.md` §2 ("The state model").
//!
//! They pin:
//!
//! - The spec's two JSON examples, the window state of tab references and the saved tab a
//!   reference's session holds, each parse, mean what the spec says, and serialize back to the
//!   same document: the same keys, the same array lengths, and the same numbers.
//! - The fields a front-end may not capture (`cursor`, `top_line`, `scroll`, `focused`, the
//!   sidebar's `mode`, `query` and toggles, and `drawer`) read as `None` when absent and are not
//!   written back as `null`.
//! - `frame.x` and `frame.y`, a tab's `root` and its `zoomed` are always written, `null` when
//!   unset, as the spec writes them.
//! - A terminal pane's `number` and `name` are written under those keys when set, and neither
//!   is written when unset, as a pane an older build saved holds them.
//! - A window's `minimized` is written only when `true`, and reads `false` when absent.
//! - A preview pane's `theme` is written by name only when it is not Traditional, and reads as
//!   Traditional when absent, naming no theme or not a string.
//! - An edit pane's `in_place` is written only when `true`, and reads `false` when absent.
//! - An edit pane's `theme` follows a preview pane's rule: written by name only when it is not
//!   Traditional, and read as Traditional when absent.
//! - Every window and tab writes its `id`, and one read with an `id` absent or malformed takes a
//!   fresh one, so the row still parses.
//! - A pane reference is a depth-first pane index or the string `"drawer"`.
//! - A project state is `{"frame": …, "tab": …}`, and its tab carries no `directory`. One with no
//!   frame is `{"tab": …}` alone, and reads back with none.
//!
//! Numbers are compared by value through [`same_json`], because the spec writes `120` where the
//! model holds an `f64`, and `serde_json` keeps `120` and `120.0` as different `Number`s.

use std::collections::HashSet;

use serde_json::Value;
use wolf_core::app_state::{
    Cursor, Drawer, Frame, Layout, Node, Pane, PaneOrientation, PaneRef, ProjectState, SavedWindow,
    SavedWindowState, Sidebar, SidebarMode, Tab, TabContent, TabReference, TabTerminals,
    TerminalLabel, Window, WindowState,
};
use wolf_core::{PreviewTheme, SessionId, TabId, WindowId};

/// The window ID of the spec's example.
const EXAMPLE_WINDOW_ID: &str = "6f1e2a7c-3b9d-4c0e-8a51-2d7f9b4e1c30";

/// The tab ID of the spec's example.
const EXAMPLE_TAB_ID: &str = "b52c9e14-7a3f-4d86-9e02-5c1a8f3d7b69";

/// The session ID of the spec's example's tab reference.
const EXAMPLE_SESSION_ID: &str = "3e9a51c4-0d27-4b8f-a6e3-71f2c8d04b95";

/// The window state example of `specs/application-state.md` §2, copied verbatim.
const WINDOW_EXAMPLE: &str = r#"{
  "windows": [
    {
      "id": "6f1e2a7c-3b9d-4c0e-8a51-2d7f9b4e1c30",
      "frame": { "x": 120, "y": 80, "width": 1400, "height": 900 },
      "active_tab": 0,
      "tabs": [
        {
          "id": "b52c9e14-7a3f-4d86-9e02-5c1a8f3d7b69",
          "machine": null,
          "session": "3e9a51c4-0d27-4b8f-a6e3-71f2c8d04b95",
          "directory": "/home/user/dev/project",
          "title": "~/dev/project"
        }
      ]
    }
  ]
}"#;

/// The saved tab example of `specs/application-state.md` §2, the one the window state example's
/// reference names, copied verbatim.
const TAB_EXAMPLE: &str = r#"{
  "id": "b52c9e14-7a3f-4d86-9e02-5c1a8f3d7b69",
  "directory": "/home/user/dev/project",
  "root": {
    "type": "layout",
    "orientation": "vertical",
    "weights": [0.5, 0.5],
    "children": [
      {
        "type": "pane",
        "kind": "edit",
        "path": "/home/user/dev/project/README.md",
        "cursor": { "line": 12, "col": 4 },
        "top_line": 1
      },
      {
        "type": "pane",
        "kind": "preview",
        "path": "/home/user/dev/project/README.md",
        "scroll": 0.25,
        "theme": "modern"
      }
    ]
  },
  "focused": 0,
  "zoomed": null,
  "sidebar": {
    "visible": true,
    "mode": "search",
    "query": "TODO",
    "case_sensitive": false,
    "use_regex": false,
    "all_files": false
  },
  "drawer": { "open": true, "share": 0.33 },
  "terminals": { "started": 1, "drawer": { "number": 1 } }
}"#;

/// A window state whose tab omits every field that is optional when read: an edit pane with no
/// `cursor` or `top_line`, a preview pane with no `scroll`, no `focused`, a sidebar holding only
/// `visible`, and no `drawer`. Its IDs are always written, so it holds them.
const SPARSE: &str = r#"{
  "windows": [
    {
      "id": "0a1b2c3d-4e5f-4a6b-8c7d-8e9f0a1b2c3d",
      "frame": { "x": 10, "y": 20, "width": 800, "height": 600 },
      "active_tab": 0,
      "tabs": [
        {
          "id": "1a2b3c4d-5e6f-4a7b-9c8d-9e0f1a2b3c4d",
          "directory": "/srv/sparse",
          "root": {
            "type": "layout",
            "orientation": "horizontal",
            "weights": [0.5, 0.5],
            "children": [
              { "type": "pane", "kind": "edit", "path": "/srv/sparse/notes.md" },
              { "type": "pane", "kind": "preview", "path": "/srv/sparse/notes.md" }
            ]
          },
          "zoomed": null,
          "sidebar": { "visible": false }
        }
      ]
    }
  ]
}"#;

/// Compares two JSON documents: objects must have the same keys, arrays the same lengths, numbers
/// the same `f64` value, and everything else must be equal. Returns the first difference, named
/// by its path from the root.
fn same_json(actual: &Value, expected: &Value, at: &str) -> Result<(), String> {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            let mut a_keys: Vec<&String> = a.keys().collect();
            let mut e_keys: Vec<&String> = e.keys().collect();
            a_keys.sort();
            e_keys.sort();
            if a_keys != e_keys {
                return Err(format!(
                    "{at}: the keys are {a_keys:?}, where the expected document has {e_keys:?}"
                ));
            }
            for (key, e_value) in e {
                same_json(&a[key], e_value, &format!("{at}.{key}"))?;
            }
            Ok(())
        }
        (Value::Array(a), Value::Array(e)) => {
            if a.len() != e.len() {
                return Err(format!(
                    "{at}: the array has {} elements, where the expected document has {}",
                    a.len(),
                    e.len()
                ));
            }
            for (i, (a_item, e_item)) in a.iter().zip(e).enumerate() {
                same_json(a_item, e_item, &format!("{at}[{i}]"))?;
            }
            Ok(())
        }
        (Value::Number(a), Value::Number(e)) if a.as_f64() == e.as_f64() => Ok(()),
        _ if actual == expected => Ok(()),
        _ => Err(format!(
            "{at}: the value is {actual}, where the expected document has {expected}"
        )),
    }
}

/// Serializes `value` to a `serde_json::Value`, panicking with `what` on failure.
fn to_value<T: serde::Serialize>(value: &T, what: &str) -> Value {
    serde_json::to_value(value).unwrap_or_else(|err| panic!("failed to serialize {what}: {err}"))
}

/// The JSON object `value` is, panicking with `what` when it is something else.
fn object<'a>(value: &'a Value, what: &str) -> &'a serde_json::Map<String, Value> {
    value
        .as_object()
        .unwrap_or_else(|| panic!("{what} must serialize to a JSON object; it is {value}"))
}

/// Parses `example` as a `T`, serializes it back, and asserts the document is the spec's.
fn assert_round_trips<T: serde::de::DeserializeOwned + serde::Serialize>(
    example: &str,
    what: &str,
) {
    let parsed: T = serde_json::from_str(example).unwrap_or_else(|err| {
        panic!("the spec's §2 example of {what} must parse; serde says: {err}")
    });
    let expected: Value = serde_json::from_str(example).expect("the spec's example is JSON");
    let written = to_value(&parsed, what);
    if let Err(diff) = same_json(&written, &expected, "$") {
        panic!(
            "the parsed spec example of {what} must serialize back to the spec's document. A key \
             the spec lacks means a field is renamed or written though absent; a missing key \
             means a field the spec writes, such as \"zoomed\": null or \"machine\": null, is \
             skipped. {diff}\nWritten: {written:#}"
        );
    }
}

/// The spec's window state example parses as a `SavedWindowState`, and its saved tab example as a
/// `Tab`, and each serializes back to the same document.
#[test]
fn the_spec_example_round_trips() {
    assert_round_trips::<SavedWindowState>(WINDOW_EXAMPLE, "a window state");
    assert_round_trips::<Tab>(TAB_EXAMPLE, "a saved tab");
}

/// The spec's two examples parse to the values the spec gives them, field by field.
#[test]
fn the_spec_example_parses_to_its_meaning() {
    let parsed: SavedWindowState = serde_json::from_str(WINDOW_EXAMPLE).unwrap_or_else(|err| {
        panic!("the spec's §2 window state example must parse as a SavedWindowState: {err}")
    });
    let expected = SavedWindowState {
        windows: vec![SavedWindow {
            id: WindowId::parse(EXAMPLE_WINDOW_ID).expect("the example's window ID is a UUID"),
            frame: Frame {
                x: Some(120.0),
                y: Some(80.0),
                width: 1400.0,
                height: 900.0,
            },
            active_tab: 0,
            minimized: false,
            tabs: vec![TabReference {
                id: TabId::parse(EXAMPLE_TAB_ID).expect("the example's tab ID is a UUID"),
                machine: None,
                session: Some(
                    SessionId::parse(EXAMPLE_SESSION_ID)
                        .expect("the example's session ID is a UUID"),
                ),
                directory: "/home/user/dev/project".to_owned(),
                title: "~/dev/project".to_owned(),
                sidebar: None,
            }],
        }],
    };
    assert_eq!(
        parsed, expected,
        "the spec's window state example must parse to one window holding one reference: on this \
         machine (machine None), to session {EXAMPLE_SESSION_ID}, its directory and title, and no \
         sidebar; the first differing field names the serde mapping that is wrong"
    );

    let parsed: Tab = serde_json::from_str(TAB_EXAMPLE).unwrap_or_else(|err| {
        panic!(
            "the spec's §2 saved tab example must parse as a Tab; an unknown variant here means \
             an enum such as the sidebar's mode is not spelled as the spec spells it: {err}"
        )
    });
    let readme = "/home/user/dev/project/README.md".to_owned();
    let expected = Tab {
        id: TabId::parse(EXAMPLE_TAB_ID).expect("the example's tab ID is a UUID"),
        directory: "/home/user/dev/project".to_owned(),
        content: TabContent {
            root: Some(Node::Layout(Layout {
                orientation: PaneOrientation::Vertical,
                weights: vec![0.5, 0.5],
                children: vec![
                    Node::Pane(Pane::Edit {
                        path: readme.clone(),
                        cursor: Some(Cursor { line: 12, col: 4 }),
                        top_line: Some(1),
                        in_place: false,
                        theme: PreviewTheme::Traditional,
                    }),
                    Node::Pane(Pane::Preview {
                        path: readme,
                        scroll: Some(0.25),
                        theme: PreviewTheme::Modern,
                    }),
                ],
            })),
            focused: Some(PaneRef::Pane(0)),
            zoomed: None,
            sidebar: Sidebar {
                visible: true,
                mode: Some(SidebarMode::Search),
                query: Some("TODO".to_owned()),
                case_sensitive: Some(false),
                use_regex: Some(false),
                all_files: Some(false),
            },
            drawer: Some(Drawer {
                open: true,
                share: 0.33,
            }),
            terminals: Some(TabTerminals {
                started: 1,
                drawer: Some(TerminalLabel {
                    number: 1,
                    name: None,
                }),
            }),
        },
    };
    assert_eq!(
        parsed, expected,
        "the spec's saved tab example must parse to the tab, layout, panes, references, sidebar \
         and drawer it describes; the first differing field names the serde mapping that is wrong"
    );
}

/// Every field that is optional when read reads as `None` when absent, and is not written back.
#[test]
fn optional_fields_read_as_nothing_to_restore() {
    let parsed: WindowState = serde_json::from_str(SPARSE).unwrap_or_else(|err| {
        panic!(
            "a tab without cursor, top_line, scroll, focused, sidebar mode, query, toggles or \
             drawer must parse, since a front-end may not capture them: {err}"
        )
    });
    let tab = &parsed.windows[0].tabs[0].content;
    let Some(Node::Layout(layout)) = &tab.root else {
        panic!(
            "the sparse tab's root must parse as a layout; it is {:?}",
            tab.root
        );
    };
    assert_eq!(
        layout.children,
        vec![
            Node::Pane(Pane::Edit {
                path: "/srv/sparse/notes.md".to_owned(),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            }),
            Node::Pane(Pane::Preview {
                path: "/srv/sparse/notes.md".to_owned(),
                scroll: None,
                theme: PreviewTheme::Traditional,
            }),
        ],
        "an edit pane without cursor and top_line, and a preview pane without scroll, must read \
         them as None, meaning nothing to restore"
    );
    assert_eq!(tab.focused, None, "an absent focused must read as None");
    assert_eq!(tab.drawer, None, "an absent drawer must read as None");
    assert_eq!(
        tab.sidebar,
        Sidebar {
            visible: false,
            mode: None,
            query: None,
            case_sensitive: None,
            use_regex: None,
            all_files: None,
        },
        "a sidebar holding only visible must read visible and leave mode, query and the three \
         toggles None"
    );

    let expected: Value = serde_json::from_str(SPARSE).expect("the sparse fixture is JSON");
    let written = to_value(&parsed, "the parsed sparse window state");
    if let Err(diff) = same_json(&written, &expected, "$") {
        panic!(
            "the sparse window state must serialize back without the fields it lacks; an extra \
             key holding null means an optional field is written when None. {diff}\nWritten: \
             {written:#}"
        );
    }
}

/// A frame whose position is unknown reads `x` and `y` as `None` and writes both as `null`.
#[test]
fn a_frame_without_a_position_writes_null_x_and_y() {
    let frame: Frame =
        serde_json::from_str(r#"{"x": null, "y": null, "width": 1024, "height": 768}"#)
            .unwrap_or_else(|err| panic!("a frame with null x and y must parse: {err}"));
    assert_eq!(
        frame,
        Frame {
            x: None,
            y: None,
            width: 1024.0,
            height: 768.0,
        },
        "null x and y must read as None, with width and height kept"
    );

    let written = to_value(&frame, "a position-less frame");
    let fields = object(&written, "a frame");
    for key in ["x", "y"] {
        assert_eq!(
            fields.get(key),
            Some(&Value::Null),
            "a position-less frame must write {key:?} as null, as the spec does for GNOME; \
             None here means the key is skipped. Written: {written}"
        );
    }
}

/// A window's `minimized` is written only when `true`, and a window without the key reads `false`.
#[test]
fn a_window_writes_minimized_only_when_true() {
    let window = |minimized: bool| Window {
        id: WindowId::random(),
        frame: Frame {
            x: Some(10.0),
            y: Some(20.0),
            width: 800.0,
            height: 600.0,
        },
        active_tab: 0,
        minimized,
        tabs: Vec::new(),
    };

    let shown = to_value(&window(false), "a window that is not minimized");
    assert_eq!(
        object(&shown, "a window").get("minimized"),
        None,
        "a window that is not minimized must write no \"minimized\" key, so §2's example and \
         every saved row stay byte-identical; Some means the field is written though false. \
         Written: {shown}"
    );
    let hidden = to_value(&window(true), "a minimized window");
    assert_eq!(
        object(&hidden, "a window").get("minimized"),
        Some(&Value::Bool(true)),
        "a minimized window must write \"minimized\": true; None means the field is never \
         written, so §5 cannot restore it minimized. Written: {hidden}"
    );

    let absent: Window = serde_json::from_str(
        r#"{"frame": {"x": 1, "y": 2, "width": 3, "height": 4}, "active_tab": 0, "tabs": []}"#,
    )
    .unwrap_or_else(|err| {
        panic!("a window without \"minimized\" must parse, as every older row does: {err}")
    });
    assert!(
        !absent.minimized,
        "a window without \"minimized\" must read false"
    );
    let present: Window = serde_json::from_str(
        r#"{"frame": {"x": 1, "y": 2, "width": 3, "height": 4}, "active_tab": 0,
            "minimized": true, "tabs": []}"#,
    )
    .unwrap_or_else(|err| panic!("a window with \"minimized\": true must parse: {err}"));
    assert!(
        present.minimized,
        "a window with \"minimized\": true must read true; false means the key is ignored on read"
    );
}

/// M1: an edit pane's `in_place` is written only when `true`, and an edit pane without the key
/// reads `false`.
#[test]
fn an_edit_pane_writes_in_place_only_when_true() {
    let pane = |in_place: bool| Pane::Edit {
        path: "/p/a.md".to_owned(),
        cursor: None,
        top_line: None,
        in_place,
        theme: PreviewTheme::Traditional,
    };

    let in_place = to_value(&pane(true), "an edit pane that edits in place");
    assert_eq!(
        object(&in_place, "an edit pane").get("in_place"),
        Some(&Value::Bool(true)),
        "an edit pane that edits in place must write \"in_place\": true; None means the field \
         is never written, or under another key, so §5 cannot restore its mode. Written: \
         {in_place}"
    );
    let back: Pane = serde_json::from_value(in_place.clone())
        .unwrap_or_else(|err| panic!("the written in-place pane {in_place} must parse: {err}"));
    assert_eq!(
        back,
        pane(true),
        "the in-place edit pane must parse back equal to what was written; read {back:?} from \
         {in_place}"
    );
    let plain = to_value(&pane(false), "a plain edit pane");
    assert_eq!(
        object(&plain, "an edit pane").get("in_place"),
        None,
        "a plain edit pane must write no \"in_place\" key, so every saved row and §2's example \
         stay byte-identical; Some means the field is written though false. Written: {plain}"
    );

    let absent: Pane = serde_json::from_str(r#"{"kind": "edit", "path": "/p/a.md"}"#)
        .unwrap_or_else(|err| {
            panic!("an edit pane without \"in_place\" must parse, as every older row does: {err}")
        });
    assert_eq!(
        absent,
        pane(false),
        "an edit pane without \"in_place\" must read as plain, in_place false; read {absent:?}"
    );
    let present: Pane =
        serde_json::from_str(r#"{"kind": "edit", "path": "/p/a.md", "in_place": true}"#)
            .unwrap_or_else(|err| panic!("an edit pane with \"in_place\": true must parse: {err}"));
    assert_eq!(
        present,
        pane(true),
        "an edit pane with \"in_place\": true must read in_place true; false means the key is \
         ignored on read. Read {present:?}"
    );
}

/// An empty tab writes `"directory": ""` and `"root": null`, and parses back equal.
#[test]
fn an_empty_tab_has_an_empty_directory_and_a_null_root() {
    let tab = Tab {
        id: TabId::random(),
        directory: String::new(),
        content: TabContent::default(),
    };
    assert_eq!(
        tab.content.root, None,
        "premise: a default TabContent has no root"
    );

    let written = to_value(&tab, "an empty tab");
    let fields = object(&written, "a tab");
    assert_eq!(
        fields.get("directory"),
        Some(&Value::String(String::new())),
        "an empty tab must write \"directory\": \"\"; written: {written}"
    );
    assert_eq!(
        fields.get("root"),
        Some(&Value::Null),
        "an empty tab must write \"root\": null, as the spec says; None here means the key is \
         skipped. Written: {written}"
    );

    let back: Tab = serde_json::from_value(written.clone())
        .unwrap_or_else(|err| panic!("an empty tab's JSON must parse back: {err}\n{written}"));
    assert_eq!(back, tab, "an empty tab must parse back equal to itself");
}

/// `focused` and `zoomed` are pane references: an index, or the string `"drawer"`.
#[test]
fn pane_references_are_an_index_or_drawer() {
    let json = r#"{
        "directory": "/srv/refs",
        "root": { "type": "pane", "kind": "terminal", "path": "/srv/refs" },
        "focused": "drawer",
        "zoomed": 2,
        "sidebar": { "visible": true },
        "drawer": { "open": true, "share": 0.5 }
    }"#;
    let tab: Tab = serde_json::from_str(json).unwrap_or_else(|err| {
        panic!(
            "a tab whose focused is \"drawer\" and whose zoomed is 2 must parse; the pane \
             reference visitor fails inside the flattened TabContent: {err}"
        )
    });
    assert_eq!(
        tab.content.focused,
        Some(PaneRef::Drawer),
        "\"focused\": \"drawer\" must read as the drawer"
    );
    assert_eq!(
        tab.content.zoomed,
        Some(PaneRef::Pane(2)),
        "\"zoomed\": 2 must read as the pane at depth-first index 2"
    );

    let written = to_value(&tab, "a tab with pane references");
    let fields = object(&written, "a tab");
    assert_eq!(
        fields.get("focused"),
        Some(&Value::String("drawer".to_owned())),
        "the drawer reference must write as the string \"drawer\"; written: {written}"
    );
    assert_eq!(
        fields.get("zoomed").and_then(Value::as_u64),
        Some(2),
        "a pane reference must write as its bare index; written: {written}"
    );

    let misspelled = json.replace(r#""focused": "drawer""#, r#""focused": "Drawer""#);
    assert!(
        serde_json::from_str::<Tab>(&misspelled).is_err(),
        "a pane reference must be an index or exactly \"drawer\"; \"Drawer\" parsed, so the \
         visitor accepts other strings"
    );
}

/// K2. A terminal pane reads and writes its `number` and `name`; one saved without them, as by a
/// build that saved none, reads both as `None` and writes neither back.
#[test]
fn a_terminal_pane_writes_its_number_and_name() {
    let named = r#"{"type":"pane","kind":"terminal","path":"/p","number":3,"name":"build"}"#;
    let node: Node = serde_json::from_str(named)
        .unwrap_or_else(|err| panic!("a terminal pane with a number and a name must parse: {err}"));
    assert_eq!(
        node,
        Node::Pane(Pane::Terminal {
            path: "/p".to_owned(),
            number: Some(3),
            name: Some("build".to_owned()),
        }),
        "a terminal pane must read \"number\": 3 and \"name\": \"build\" as Some of each; a None \
         means that key is read under another name"
    );
    let expected: Value = serde_json::from_str(named).expect("the named pane is JSON");
    let written = to_value(&node, "a named terminal pane");
    if let Err(diff) = same_json(&written, &expected, "$") {
        panic!(
            "a named terminal pane must write back its number and name under those keys. {diff}\n\
             Written: {written:#}"
        );
    }

    let bare = r#"{"type":"pane","kind":"terminal","path":"/p"}"#;
    let node: Node = serde_json::from_str(bare).unwrap_or_else(|err| {
        panic!(
            "a terminal pane without a number or a name, as an older build saved, must parse: \
             {err}"
        )
    });
    assert_eq!(
        node,
        Node::Pane(Pane::Terminal {
            path: "/p".to_owned(),
            number: None,
            name: None,
        }),
        "a terminal pane without number and name must read both as None"
    );
    let expected: Value = serde_json::from_str(bare).expect("the bare pane is JSON");
    let written = to_value(&node, "a terminal pane without a number or a name");
    if let Err(diff) = same_json(&written, &expected, "$") {
        panic!(
            "a terminal pane without a number or a name must write neither back; an extra key \
             holding null means one is written when None. {diff}\nWritten: {written:#}"
        );
    }
}

/// Whether `value` holds a `directory` key at any depth.
fn has_directory_key(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.contains_key("directory") || map.values().any(has_directory_key),
        Value::Array(items) => items.iter().any(has_directory_key),
        _ => false,
    }
}

/// A project state is a frame and one tab, and nothing in it names a directory.
#[test]
fn a_project_state_is_a_frame_and_a_tab_without_a_directory() {
    let state = ProjectState {
        frame: Some(Frame {
            x: Some(40.0),
            y: None,
            width: 900.0,
            height: 700.0,
        }),
        tab: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: "/srv/project/main.md".to_owned(),
                cursor: Some(Cursor { line: 3, col: 1 }),
                top_line: Some(2),
                in_place: false,
                theme: PreviewTheme::Traditional,
            })),
            focused: Some(PaneRef::Pane(0)),
            zoomed: None,
            sidebar: Sidebar::default(),
            drawer: Some(Drawer {
                open: false,
                share: 0.25,
            }),
            terminals: None,
        },
    };

    let written = to_value(&state, "a project state");
    let mut keys: Vec<&String> = object(&written, "a project state").keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        ["frame", "tab"],
        "a project state must be exactly {{\"frame\", \"tab\"}}; written: {written}"
    );
    assert!(
        !has_directory_key(&written),
        "a project state's tab has no directory, because the directory is the row's key; \
         written: {written}"
    );

    let back: ProjectState = serde_json::from_value(written.clone())
        .unwrap_or_else(|err| panic!("a project state's JSON must parse back: {err}\n{written}"));
    assert_eq!(
        back, state,
        "a project state must parse back equal to itself"
    );
}

/// X9: a project state with no frame, as a session server writes one for a directory whose row
/// held none, is `{"tab": …}` alone, and that document reads back with no frame.
#[test]
fn a_project_state_without_a_frame_is_its_tab_alone() {
    let state = ProjectState {
        frame: None,
        tab: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: "/srv/frameless/main.md".to_owned(),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            })),
            ..TabContent::default()
        },
    };
    let written = to_value(&state, "a frameless project state");
    let keys: Vec<&String> = object(&written, "a project state").keys().collect();
    assert_eq!(
        keys,
        ["tab"],
        "a project state with no frame must write only \"tab\"; a \"frame\" key, null or not, \
         means a frame of None is written. Written: {written}"
    );

    let tab_only = serde_json::json!({ "tab": written["tab"].clone() });
    let back: ProjectState = serde_json::from_value(tab_only.clone()).unwrap_or_else(|err| {
        panic!("{{\"tab\": …}} with no frame must parse as a project state: {err}\n{tab_only}")
    });
    assert_eq!(
        back, state,
        "{{\"tab\": …}} must read back with frame None and the same tab"
    );
}

/// Whether `text` is a lowercase version-4 UUID in the `8-4-4-4-12` form.
fn is_v4(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, &b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
        && bytes[14] == b'4'
}

/// M1: every window and every tab writes its ID as its `id` key, and parses back with it.
#[test]
fn ids_are_written_on_every_window_and_tab() {
    let tab = |directory: &str| Tab {
        id: TabId::random(),
        directory: directory.to_owned(),
        content: TabContent::default(),
    };
    let window = |tabs: Vec<Tab>| Window {
        id: WindowId::random(),
        frame: Frame {
            x: None,
            y: None,
            width: 800.0,
            height: 600.0,
        },
        active_tab: 0,
        minimized: false,
        tabs,
    };
    let state = WindowState {
        windows: vec![
            window(vec![tab("/ids/a"), tab("/ids/b")]),
            window(vec![tab("/ids/c")]),
        ],
    };

    let written = to_value(&state, "a two-window state");
    for (w, window) in state.windows.iter().enumerate() {
        assert_eq!(
            written["windows"][w]["id"],
            Value::String(window.id.to_string()),
            "window {w} must write \"id\" as its ID's string {}; null means the window's ID is \
             not written, so no relaunch can keep it. Written: {written}",
            window.id
        );
        for (t, tab) in window.tabs.iter().enumerate() {
            assert_eq!(
                written["windows"][w]["tabs"][t]["id"],
                Value::String(tab.id.to_string()),
                "tab {t} of window {w} must write \"id\" as its ID's string {}; null means the \
                 tab's ID is not written. Written: {written}",
                tab.id
            );
        }
    }

    let back: WindowState = serde_json::from_value(written.clone())
        .unwrap_or_else(|err| panic!("the written state must parse back: {err}\n{written}"));
    assert_eq!(
        back, state,
        "the written state must parse back equal, IDs included; other IDs mean the written \"id\" \
         is not read"
    );
}

/// M2: a window or tab whose `id` is absent or malformed still parses, with a fresh ID, and a
/// well-formed `id` is kept.
#[test]
fn an_id_absent_or_malformed_reads_as_a_fresh_one() {
    let (window_kept, tab_kept) = (
        "7c4e2f10-9a3b-4d5e-8f60-1a2b3c4d5e6f",
        "3e9d1c2b-6a5f-4e8d-b7c6-5d4e3f2a1b0c",
    );
    let json = format!(
        r#"{{
  "windows": [
    {{
      "frame": {{ "x": null, "y": null, "width": 800, "height": 600 }},
      "active_tab": 0,
      "tabs": [
        {{ "directory": "", "root": null, "zoomed": null, "sidebar": {{ "visible": false }} }},
        {{ "id": null, "directory": "", "root": null, "zoomed": null,
           "sidebar": {{ "visible": false }} }},
        {{ "id": "nope", "directory": "", "root": null, "zoomed": null,
           "sidebar": {{ "visible": false }} }},
        {{ "id": 7, "directory": "", "root": null, "zoomed": null,
           "sidebar": {{ "visible": false }} }}
      ]
    }},
    {{
      "id": "{window_kept}",
      "frame": {{ "x": null, "y": null, "width": 800, "height": 600 }},
      "active_tab": 0,
      "tabs": [
        {{ "id": "{tab_kept}", "directory": "", "root": null, "zoomed": null,
           "sidebar": {{ "visible": false }} }}
      ]
    }}
  ]
}}"#
    );
    let state: WindowState = serde_json::from_str(&json).unwrap_or_else(|err| {
        panic!(
            "a window state whose IDs are absent, null, \"nope\" or 7 must parse, since a bad ID \
             costs the ID and not the window: {err}"
        )
    });
    assert_eq!(
        state.windows.len(),
        2,
        "both windows must be read; read {:?}",
        state.windows
    );
    assert_eq!(
        (
            state.windows[1].id.to_string(),
            state.windows[1].tabs[0].id.to_string()
        ),
        (window_kept.to_owned(), tab_kept.to_owned()),
        "a well-formed window ID and tab ID must be kept as written"
    );

    let fresh: Vec<String> = std::iter::once(state.windows[0].id.to_string())
        .chain(state.windows[0].tabs.iter().map(|tab| tab.id.to_string()))
        .collect();
    for id in &fresh {
        assert!(
            is_v4(id),
            "an ID read for an absent or malformed \"id\" must be a fresh random version-4 UUID; \
             {id:?} is not, so a fixed placeholder stands in for it. Read: {fresh:?}"
        );
    }
    let all: HashSet<&str> = fresh
        .iter()
        .map(String::as_str)
        .chain([window_kept, tab_kept])
        .collect();
    assert_eq!(
        all.len(),
        fresh.len() + 2,
        "the fresh IDs {fresh:?} must differ from one another and from the kept {window_kept} \
         and {tab_kept}; {} distinct of {} means one ID was shared",
        all.len(),
        fresh.len() + 2
    );
}

/// A saved preview leaf of `/p/a.md` in `theme`.
fn preview_leaf(theme: PreviewTheme) -> Node {
    Node::Pane(Pane::Preview {
        path: "/p/a.md".to_owned(),
        scroll: None,
        theme,
    })
}

/// AS1: a preview pane in Modern writes `"theme":"modern"` and reads back in Modern.
#[test]
fn a_preview_pane_writes_its_theme_by_name() {
    let leaf = preview_leaf(PreviewTheme::Modern);
    let text = serde_json::to_string(&leaf).expect("a preview leaf serializes");
    assert!(
        text.contains(r#""theme":"modern""#),
        "a preview pane in Modern must write \"theme\":\"modern\", the theme's name; it wrote \
         {text}"
    );
    let back: Node = serde_json::from_str(&text).expect("a written preview leaf parses");
    assert_eq!(
        back, leaf,
        "the preview pane written as {text} must read back in Modern"
    );
}

/// AS2: a preview pane in Traditional writes no `theme`.
#[test]
fn a_preview_pane_in_traditional_writes_no_theme() {
    let text = serde_json::to_string(&preview_leaf(PreviewTheme::Traditional))
        .expect("a preview leaf serializes");
    let value: Value = serde_json::from_str(&text).expect("the written leaf is JSON");
    assert!(
        !object(&value, "the written preview leaf").contains_key("theme"),
        "a preview pane in Traditional must write no \"theme\", so a tab saved before themes \
         reads back byte for byte; it wrote {text}"
    );
}

/// AS3: a saved preview pane with no `theme`, one naming no theme, or one that is no string reads
/// in Traditional.
#[test]
fn a_missing_or_unknown_theme_reads_as_traditional() {
    for (what, theme) in [
        ("with no theme", ""),
        ("naming no theme", r#","theme":"gothic""#),
        ("whose theme is a number", r#","theme":7"#),
    ] {
        let text = format!(r#"{{"type":"pane","kind":"preview","path":"/p/a.md"{theme}}}"#);
        let parsed: Result<Node, _> = serde_json::from_str(&text);
        assert!(
            matches!(&parsed, Ok(node) if *node == preview_leaf(PreviewTheme::Traditional)),
            "a saved preview pane {what}, {text}, must read as a preview of /p/a.md in \
             Traditional, but read {parsed:?}. An error means the row's whole tab is lost to one \
             theme it cannot read"
        );
    }
}

/// An edit pane of `/p/a.md` that edits in place, in `theme`.
fn in_place_edit(theme: PreviewTheme) -> Pane {
    Pane::Edit {
        path: "/p/a.md".to_owned(),
        cursor: None,
        top_line: None,
        in_place: true,
        theme,
    }
}

/// AS4: an edit pane in place in Modern writes `"theme": "modern"` and reads back in Modern.
#[test]
fn an_in_place_edit_pane_writes_its_theme_by_name() {
    let pane = in_place_edit(PreviewTheme::Modern);
    let value = to_value(&pane, "an in-place edit pane in Modern");
    assert_eq!(
        object(&value, "an edit pane").get("theme"),
        Some(&Value::String("modern".to_owned())),
        "an edit pane in place in Modern must write \"theme\": \"modern\", the theme's name; None \
         means the theme is never written, so a restore cannot give it back. Written: {value}"
    );
    let back: Pane = serde_json::from_value(value.clone())
        .unwrap_or_else(|err| panic!("the written in-place pane {value} must parse: {err}"));
    assert_eq!(
        back, pane,
        "the in-place edit pane written as {value} must read back in Modern; read {back:?}"
    );
}

/// AS5: an edit pane in place in Traditional writes no `theme`.
#[test]
fn an_edit_pane_in_traditional_writes_no_theme() {
    let value = to_value(
        &in_place_edit(PreviewTheme::Traditional),
        "an in-place edit pane in Traditional",
    );
    assert_eq!(
        object(&value, "an edit pane").get("theme"),
        None,
        "an edit pane in Traditional must write no \"theme\", as a preview pane in Traditional \
         writes none; Some means Traditional is written by name. Written: {value}"
    );
}

/// AS6: an edit pane saved in place with no `theme`, as a tab saved before edit panes carried
/// one holds it, reads in place and in Traditional.
#[test]
fn an_edit_pane_saved_with_no_theme_reads_as_traditional() {
    let text = r#"{"kind":"edit","path":"/p/a.md","in_place":true}"#;
    let parsed: Result<Pane, _> = serde_json::from_str(text);
    assert!(
        matches!(&parsed, Ok(pane) if *pane == in_place_edit(PreviewTheme::Traditional)),
        "an edit pane saved in place with no \"theme\", {text}, must read as an in-place edit \
         pane of /p/a.md in Traditional, but read {parsed:?}. An error means every tab saved \
         before edit panes carried a theme is lost"
    );
}

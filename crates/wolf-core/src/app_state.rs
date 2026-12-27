//! The application-state model of `specs/application-state.md` §2, the rule of §4
//! that picks a directory's project state, and the restore-side helpers of §5.
//!
//! The model's producer is core: each core captures its tab (`crate::saved_tab`), and
//! [`join_windows`] joins the tabs cores post with the [`WindowEntry`]s a front-end submits.
//!
//! The types serialize to the spec's JSON. These fields are always written, as
//! `null` when unset: [`Frame::x`], [`Frame::y`], [`TabContent::root`] and
//! [`TabContent::zoomed`]. These are optional when read, an absent one meaning
//! "nothing to restore", and are not written when `None`: a pane's `cursor`,
//! `top_line` and `scroll`, a terminal pane's `number` and `name`, a tab's `focused`,
//! `drawer` and `terminals`, and the sidebar's `mode`, `query` and three toggles.
//! [`Window::minimized`] and an edit pane's `in_place` are written only when `true`, and an
//! absent one reads `false`.
//! A pane's `theme`, a preview pane's or an edit pane's, is not written when it is Traditional,
//! and a missing or unknown one reads as Traditional.
//! A window's and a tab's `id` are always written, and one absent or malformed when
//! read reads as a fresh random ID. A [`TabReference`]'s `machine` and `session` are
//! always written, and its `sidebar` only for an empty tab
//! (`specs/application-state.md#tab-reference`).
//!
//! A [`PaneRef`] names a pane by its index among the root's panes in depth-first
//! order, or the drawer. That is safe across a restore because [`restored_tab`]
//! replaces a pane in place, so no index shifts, and it drops a zoom on a pane it
//! replaced.
//!
//! The rebuild document the captive Neovim's `_G.wolf_rebuild_layout` decodes is a
//! wire format of its own, separate from this model, and [`tab_rebuild_spec`] is its
//! producer. It keeps `preview` and `terminal` booleans rather than `kind`, because
//! that is the shape `init.lua` decodes, and marks the focused leaf with
//! `"focused": true` so the rebuild leaves Neovim on it. A terminal leaf carries its pane's
//! `number` and `name` when it holds them, for core, which starts its terminal; `init.lua`
//! ignores them.
//!
//! See `specs/application-state.md#2-the-state-model`,
//! `specs/application-state.md#which-tab-becomes-a-directorys-project-state` and
//! `specs/application-state.md#5-restoring-at-launch`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ids::{SessionId, TabId, WindowId};
use crate::markdown::PreviewTheme;
use crate::nav_history::abbreviate_home;

/// The title of an empty tab, and of a tab reference to one.
pub const EMPTY_TAB_TITLE: &str = "Wolf";

/// The axis along which a [`Layout`] divides its area.
///
/// Serialized as the lowercase strings `"horizontal"` / `"vertical"`. A
/// `.horizontal` split stacks its panes top/bottom (dividing HEIGHT); a
/// `.vertical` split places them side by side (dividing WIDTH) — matching the
/// `wolf-ffi` `orientation` table (horizontal == 0, vertical == 1), mirrored in Swift by
/// `Orientation` in `crates/wolf-macos/Sources/WolfKeyMap/PaneLayout.swift`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneOrientation {
    /// Panes stacked top/bottom; the divider runs horizontally and splits HEIGHT.
    Horizontal,
    /// Panes side by side; the divider runs vertically and splits WIDTH.
    Vertical,
}

/// Every open window, in stacking order, frontmost first, with minimized windows
/// behind all others, each tab whole: the window state as a front-end restores it and
/// as the store joins it. Its saved form, a reference per tab, is [`SavedWindowState`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    /// The windows, frontmost first.
    pub windows: Vec<Window>,
}

/// One window: its ID, its normal frame, its tabs in tab-bar order, and the selected one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// The window's ID, kept for as long as the window is open and across a restore.
    #[serde(default = "WindowId::random", deserialize_with = "window_id_or_fresh")]
    pub id: WindowId,
    /// The window's un-maximized, non-fullscreen geometry, in the writing
    /// front-end's coordinates.
    pub frame: Frame,
    /// The index into `tabs` of the selected tab.
    pub active_tab: usize,
    /// The window's tabs, in tab-bar order.
    pub tabs: Vec<Tab>,
    /// Whether the window is minimized. Written only when `true`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub minimized: bool,
}

/// The window state as `window_state` saves it: every window, in stacking order, each tab a
/// [`TabReference`] to the session whose `session_state` row holds the saved tab.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedWindowState {
    /// The windows, frontmost first.
    pub windows: Vec<SavedWindow>,
}

/// One window of a [`SavedWindowState`]: a [`Window`] whose tabs are references.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    /// The window's ID, as [`Window::id`].
    #[serde(default = "WindowId::random", deserialize_with = "window_id_or_fresh")]
    pub id: WindowId,
    /// The window's normal frame, as [`Window::frame`].
    pub frame: Frame,
    /// The index into `tabs` of the selected tab.
    pub active_tab: usize,
    /// The window's tab references, in tab-bar order.
    pub tabs: Vec<TabReference>,
    /// Whether the window is minimized. Written only when `true`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub minimized: bool,
}

/// One tab of a [`SavedWindow`]: a reference to the session the tab shows
/// (`specs/application-state.md#tab-reference`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabReference {
    /// The tab's ID.
    #[serde(default = "TabId::random", deserialize_with = "tab_id_or_fresh")]
    pub id: TabId,
    /// The machine the session runs on, `None` for the application's own.
    pub machine: Option<String>,
    /// The session whose `session_state` row holds the saved tab, `None` for an empty tab.
    pub session: Option<SessionId>,
    /// The saved tab's directory, or `""` for an empty tab.
    pub directory: String,
    /// The title the tab shows until its session is reached, as [`tab_title`] gives it.
    #[serde(default)]
    pub title: String,
    /// An empty tab's sidebar, which no session holds; `None` for a tab with a session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<Sidebar>,
}

/// The title of a tab in `directory`: [`EMPTY_TAB_TITLE`] for an empty tab, else the directory
/// with `home` written `~`.
#[must_use]
pub fn tab_title(directory: &str, home: Option<&Path>) -> String {
    if directory.is_empty() {
        return EMPTY_TAB_TITLE.to_owned();
    }
    home.and_then(|home| abbreviate_home(directory, home))
        .unwrap_or_else(|| directory.to_owned())
}

/// `state` as `window_state` saves it: each tab a reference to its session in `sessions`, on
/// its machine in `machines` or else this one, titled by [`tab_title`] with `home`, or
/// `<machine>:<directory>` for a tab of another machine. An empty tab names no session and keeps
/// its sidebar; a folder tab with no session in `sessions` names none.
#[must_use]
pub fn saved_windows(
    state: &WindowState,
    sessions: &HashMap<TabId, SessionId>,
    machines: &HashMap<TabId, String>,
    home: Option<&Path>,
) -> SavedWindowState {
    let reference = |tab: &Tab| {
        let machine = machines.get(&tab.id).cloned();
        let title = match &machine {
            Some(machine) => format!("{machine}:{}", tab.directory),
            None => tab_title(&tab.directory, home),
        };
        TabReference {
            id: tab.id,
            machine,
            session: if tab.directory.is_empty() {
                None
            } else {
                sessions.get(&tab.id).copied()
            },
            directory: tab.directory.clone(),
            title,
            sidebar: tab
                .directory
                .is_empty()
                .then(|| tab.content.sidebar.clone()),
        }
    };
    SavedWindowState {
        windows: state
            .windows
            .iter()
            .map(|window| SavedWindow {
                id: window.id,
                frame: window.frame,
                active_tab: window.active_tab,
                tabs: window.tabs.iter().map(reference).collect(),
                minimized: window.minimized,
            })
            .collect(),
    }
}

/// The tab `reference` names: its session's saved tab in `tabs`, with the reference's ID, or for
/// a reference to no session an empty tab with its sidebar. `None` when its session has no tab
/// in `tabs`, and for a reference to no session whose directory is not `""`.
///
/// A reference that names a machine resolves to a tab on its directory with default content,
/// never to a row of `tabs`: that machine's `wolf.sqlite` holds its session's row.
#[must_use]
pub fn resolved_tab(reference: &TabReference, tabs: &HashMap<SessionId, Tab>) -> Option<Tab> {
    if reference.machine.is_some() {
        return Some(Tab {
            id: reference.id,
            directory: reference.directory.clone(),
            content: TabContent::default(),
        });
    }
    let Some(session) = reference.session else {
        return reference.directory.is_empty().then(|| Tab {
            id: reference.id,
            directory: String::new(),
            content: TabContent {
                sidebar: reference.sidebar.clone().unwrap_or_default(),
                ..TabContent::default()
            },
        });
    };
    let mut tab = tabs.get(&session)?.clone();
    tab.id = reference.id;
    Some(tab)
}

/// `saved` with each reference replaced by [`resolved_tab`]'s tab from `tabs`. A reference that
/// resolves to nothing is left out, and so is a window left with no tab; a window's
/// `active_tab` moves as [`join_windows`] moves it.
#[must_use]
pub fn resolved_windows(saved: &SavedWindowState, tabs: &HashMap<SessionId, Tab>) -> WindowState {
    let mut resolved = HashMap::new();
    let entries: Vec<WindowEntry> = saved
        .windows
        .iter()
        .map(|window| WindowEntry {
            id: window.id,
            frame: window.frame,
            active_tab: window.active_tab,
            minimized: window.minimized,
            tabs: window
                .tabs
                .iter()
                .map(|reference| {
                    if let Some(tab) = resolved_tab(reference, tabs) {
                        resolved.insert(reference.id, tab);
                    }
                    TabEntry::Core(reference.id)
                })
                .collect(),
        })
        .collect();
    join_windows(&entries, &resolved, &[]).map_or_else(WindowState::default, |(state, _)| state)
}

/// One tab of a [`WindowEntry`]: the tab a core posts, or a saved tab no core holds.
// Boxing `Saved` would change a public variant both front-ends build; a window's few
// entries make the size moot.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum TabEntry {
    /// The tab the core with this ID posts to the store.
    Core(TabId),
    /// A saved tab no core holds, written as given, such as a tab whose core failed to start.
    Saved(Tab),
}

/// One window as a front-end submits it: a [`Window`] whose tabs are [`TabEntry`]s, which
/// [`join_windows`] resolves.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowEntry {
    /// The window's ID, as [`Window::id`].
    pub id: WindowId,
    /// The window's normal frame, as [`Window::frame`].
    pub frame: Frame,
    /// The index into `tabs` of the selected tab.
    pub active_tab: usize,
    /// Whether the window is minimized.
    pub minimized: bool,
    /// The window's tabs, in tab-bar order.
    pub tabs: Vec<TabEntry>,
}

impl From<Window> for WindowEntry {
    /// The window with every tab a [`TabEntry::Saved`].
    fn from(window: Window) -> Self {
        WindowEntry {
            id: window.id,
            frame: window.frame,
            active_tab: window.active_tab,
            minimized: window.minimized,
            tabs: window.tabs.into_iter().map(TabEntry::Saved).collect(),
        }
    }
}

/// The window state `windows` name, each [`TabEntry::Core`] replaced by the tab `tabs` holds
/// under its ID, with `recency` remapped to the tabs left. `None` when no window is left.
///
/// A core entry with nothing in `tabs` is left out, and so is a window with no entry left.
/// A window's `active_tab` becomes its selected entry's new index when that entry is left,
/// else the first entry of the window's recency that is left, else `0`. `recency[w]` names
/// window `w`'s entries, most recently selected first; an index it names that is left out
/// is dropped.
#[must_use]
pub fn join_windows(
    windows: &[WindowEntry],
    tabs: &HashMap<TabId, Tab>,
    recency: &[Vec<usize>],
) -> Option<(WindowState, Vec<Vec<usize>>)> {
    let mut state = WindowState::default();
    let mut joined_recency = Vec::new();
    for (w, window) in windows.iter().enumerate() {
        // The new index of each entry, `None` for one left out.
        let mut index = Vec::with_capacity(window.tabs.len());
        let mut kept = Vec::new();
        for entry in &window.tabs {
            let tab = match entry {
                TabEntry::Core(id) => tabs.get(id),
                TabEntry::Saved(tab) => Some(tab),
            };
            index.push(tab.map(|_| kept.len()));
            if let Some(tab) = tab {
                kept.push(tab.clone());
            }
        }
        if kept.is_empty() {
            continue;
        }
        let new_index = |old: usize| index.get(old).copied().flatten();
        let recent: Vec<usize> = recency
            .get(w)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter_map(|&old| new_index(old))
            .collect();
        let active_tab = new_index(window.active_tab)
            .or_else(|| recent.first().copied())
            .unwrap_or(0);
        state.windows.push(Window {
            id: window.id,
            frame: window.frame,
            active_tab,
            tabs: kept,
            minimized: window.minimized,
        });
        joined_recency.push(recent);
    }
    (!state.windows.is_empty()).then_some((state, joined_recency))
}

/// One open window as the `wolf` command reports it (`specs/wolf-command.md#3-commands`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenWindow {
    /// The window's ID.
    pub id: WindowId,
    /// Whether the window is first in the stacking order.
    pub frontmost: bool,
    /// Whether the window holds the keyboard focus.
    pub focused: bool,
    /// The window's open tabs, in tab-bar order.
    pub tabs: Vec<OpenTab>,
}

/// One tab of an [`OpenWindow`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTab {
    /// The tab's ID.
    pub id: TabId,
    /// Whether the tab is its window's selected tab.
    pub active: bool,
    /// The session of a folder tab, which `get-tab` reports; `None` for an empty tab. Only
    /// [`AppStateStore::open_windows`](crate::AppStateStore::open_windows) fills it, and
    /// `get-window`'s rows leave it out.
    #[serde(skip)]
    pub session: Option<SessionId>,
}

/// The open windows `windows` names, in its order. A window's [`TabEntry::Core`] entries are its
/// open tabs, a [`TabEntry::Saved`] entry is no open tab, and a window with no open tab is left
/// out. The first window left is frontmost, the one whose ID is `focused` is focused, and a tab
/// is active when its entry is its window's `active_tab`.
#[must_use]
pub fn open_windows(windows: &[WindowEntry], focused: Option<WindowId>) -> Vec<OpenWindow> {
    let mut open = Vec::new();
    for window in windows {
        let tabs: Vec<OpenTab> = window
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| match entry {
                TabEntry::Core(id) => Some(OpenTab {
                    id: *id,
                    active: index == window.active_tab,
                    session: None,
                }),
                TabEntry::Saved(_) => None,
            })
            .collect();
        if tabs.is_empty() {
            continue;
        }
        open.push(OpenWindow {
            id: window.id,
            frontmost: open.is_empty(),
            focused: focused == Some(window.id),
            tabs,
        });
    }
    open
}

/// The window ID `deserializer` holds as a string that parses, else a fresh one.
fn window_id_or_fresh<'de, D: Deserializer<'de>>(deserializer: D) -> Result<WindowId, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .and_then(WindowId::parse)
        .unwrap_or_else(WindowId::random))
}

/// Whether `theme` is Traditional, which a saved pane does not write.
fn is_traditional(theme: &PreviewTheme) -> bool {
    *theme == PreviewTheme::Traditional
}

/// The tab ID `deserializer` holds as a string that parses, else a fresh one.
fn tab_id_or_fresh<'de, D: Deserializer<'de>>(deserializer: D) -> Result<TabId, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .and_then(TabId::parse)
        .unwrap_or_else(TabId::random))
}

/// A window's normal frame. `x` and `y` are `None` on a platform that cannot
/// report a window's position, which GNOME always is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// The origin's x coordinate, or `None` when unknown.
    pub x: Option<f64>,
    /// The origin's y coordinate, or `None` when unknown.
    pub y: Option<f64>,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// A saved tab: its ID and directory plus its [`TabContent`], flattened into one JSON object.
/// Its `id` is that of the tab it was saved from, which a restore gives the tab its
/// [`TabReference`] names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    /// The tab's ID, which a restore keeps.
    #[serde(default = "TabId::random", deserialize_with = "tab_id_or_fresh")]
    pub id: TabId,
    /// The absolute canonical path of the tab's Neovim's working directory, or
    /// `""` for an empty tab, whose `root` is `None`.
    pub directory: String,
    /// Everything else the tab holds, which is also a project state's tab.
    #[serde(flatten)]
    pub content: TabContent,
}

/// What a tab holds besides its directory: the tab of a [`ProjectState`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TabContent {
    /// The root node, a layout or a lone pane; `None` for an empty tab.
    pub root: Option<Node>,
    /// The focused pane or the drawer; `None` when there is nothing to restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<PaneRef>,
    /// The zoomed pane or the drawer; `None` when nothing is zoomed.
    pub zoomed: Option<PaneRef>,
    /// The sidebar's visibility, mode and search panel.
    pub sidebar: Sidebar,
    /// The terminal drawer; `None` when there is nothing to restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawer: Option<Drawer>,
    /// The session's count of started terminals and the open drawer's terminal; `None` when
    /// it has started none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminals: Option<TabTerminals>,
}

/// A node of a tab's tree, tagged by `"type"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Node {
    /// A split of its children.
    Layout(Layout),
    /// A leaf.
    Pane(Pane),
}

/// A split of its area along `orientation`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// The axis the children are laid out along.
    pub orientation: PaneOrientation,
    /// The per-child weights, parallel to `children`.
    pub weights: Vec<f64>,
    /// The children, left to right or top to bottom.
    pub children: Vec<Node>,
}

/// A leaf of a tab's tree, tagged by `"kind"`. What `path` means depends on the
/// kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Pane {
    /// An editor window.
    Edit {
        /// The buffer's absolute file path, or `""` for a buffer that is not a
        /// file.
        path: String,
        /// The cursor, as `nvim_win_get_cursor` reports it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cursor: Option<Cursor>,
        /// The 1-based first visible line.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top_line: Option<u32>,
        /// Whether the pane edits in place (`specs/pane-model.md#edit-in-place`). Written only
        /// when `true`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        in_place: bool,
        /// The theme of a pane that edits in place (`specs/pane-model.md#preview-themes`), as a
        /// preview pane's `theme`; Traditional for any other edit pane.
        #[serde(skip_serializing_if = "is_traditional", default)]
        theme: PreviewTheme,
    },
    /// A Markdown preview.
    Preview {
        /// The absolute path of the Markdown source.
        path: String,
        /// The fraction of the page's scrollable height above the viewport, from
        /// `0` to `1`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scroll: Option<f64>,
        /// The pane's preview theme (`specs/pane-model.md#preview-themes`).
        #[serde(default, skip_serializing_if = "is_traditional")]
        theme: PreviewTheme,
    },
    /// A terminal pane, which restores as a fresh shell with its number and name.
    Terminal {
        /// The directory the shell starts in.
        path: String,
        /// The terminal's number among those its session started; `None` from a build that
        /// saved none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<u64>,
        /// The name a person gave the terminal; `None` for its default name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

impl Pane {
    /// The pane's `path`, whatever its kind.
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Pane::Edit { path, .. } | Pane::Preview { path, .. } | Pane::Terminal { path, .. } => {
                path
            }
        }
    }
}

impl Node {
    /// The panes under this node, in depth-first order: the order a [`PaneRef`]
    /// indexes.
    #[must_use]
    pub fn panes(&self) -> Vec<&Pane> {
        fn walk<'a>(node: &'a Node, out: &mut Vec<&'a Pane>) {
            match node {
                Node::Pane(pane) => out.push(pane),
                Node::Layout(layout) => layout.children.iter().for_each(|c| walk(c, out)),
            }
        }
        let mut out = Vec::new();
        walk(self, &mut out);
        out
    }
}

/// An edit pane's cursor: `line` 1-based, `col` a 0-based byte column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    /// The 1-based line.
    pub line: u32,
    /// The 0-based byte column.
    pub col: u32,
}

/// A reference to a pane of a tab, for `focused` and `zoomed`.
///
/// Serialized as the pane's bare depth-first index, or as the string `"drawer"`;
/// any other string fails to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneRef {
    /// The pane at this index among the root's panes, in depth-first order.
    Pane(usize),
    /// The terminal drawer.
    Drawer,
}

/// The string a [`PaneRef::Drawer`] serializes as.
const DRAWER_REF: &str = "drawer";

impl Serialize for PaneRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            PaneRef::Pane(index) => serializer.serialize_u64(*index as u64),
            PaneRef::Drawer => serializer.serialize_str(DRAWER_REF),
        }
    }
}

impl<'de> Deserialize<'de> for PaneRef {
    /// Goes through `deserialize_any`, which also works inside the flattened
    /// [`TabContent`], where serde buffers the value before this sees it.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PaneRefVisitor;

        impl Visitor<'_> for PaneRefVisitor {
            type Value = PaneRef;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "a pane index or \"{DRAWER_REF}\"")
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<PaneRef, E> {
                usize::try_from(v)
                    .map(PaneRef::Pane)
                    .map_err(|_| E::invalid_value(de::Unexpected::Unsigned(v), &self))
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<PaneRef, E> {
                u64::try_from(v)
                    .map_err(|_| E::invalid_value(de::Unexpected::Signed(v), &self))
                    .and_then(|v| self.visit_u64(v))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<PaneRef, E> {
                if v == DRAWER_REF {
                    Ok(PaneRef::Drawer)
                } else {
                    Err(E::invalid_value(de::Unexpected::Str(v), &self))
                }
            }
        }

        deserializer.deserialize_any(PaneRefVisitor)
    }
}

/// A tab's sidebar. Everything but `visible` is `None` when there is nothing to
/// restore; the toggles mirror [`crate::SearchOptions`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sidebar {
    /// Whether the sidebar is visible.
    pub visible: bool,
    /// Which panel the sidebar shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<SidebarMode>,
    /// The search panel's query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// The search panel's case-sensitivity toggle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_sensitive: Option<bool>,
    /// The search panel's regex toggle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_regex: Option<bool>,
    /// The search panel's all-files toggle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_files: Option<bool>,
}

impl Default for Sidebar {
    /// A visible sidebar with nothing else to restore.
    fn default() -> Self {
        Self {
            visible: true,
            mode: None,
            query: None,
            case_sensitive: None,
            use_regex: None,
            all_files: None,
        }
    }
}

/// The panel a sidebar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarMode {
    /// The file tree.
    Tree,
    /// The content-search panel.
    Search,
}

/// A tab's terminal drawer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drawer {
    /// Whether the drawer is open.
    pub open: bool,
    /// The fraction of the pane area's height the drawer takes.
    pub share: f64,
}

/// A terminal's number among those its session started, and the name a person gave it, `None`
/// for its default name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalLabel {
    /// The terminal's number, from 1.
    pub number: u64,
    /// The name a person gave the terminal; `None` for its default name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A tab's terminals: its session's count of started terminals and the open drawer's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabTerminals {
    /// How many terminals the session had started, which a restored session counts on from.
    pub started: u64,
    /// The number and name of the terminal an open drawer shows; `None` when it shows none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawer: Option<TerminalLabel>,
}

/// What Open Folder restores for one directory: one window holding one tab.
///
/// Its JSON is `{"tab": …}`, with `"frame"` when the frame is known. The tab has no
/// `directory`, because the directory is the row's key, and no `active_tab`, which a
/// one-tab window does not need.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectState {
    /// The frame of the window the tab came from; `None` when a session server wrote the
    /// project state and its row held none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    /// The tab.
    pub tab: TabContent,
}

/// Which tab §4 stores as `directory`'s project state, as `(window, tab)` indices
/// into `state`, or `None` for `""` and for a directory with no tab open.
///
/// 1. The active tab of the first window, in `state`'s frontmost-first order,
///    whose active tab is in `directory`. An out-of-range `active_tab` counts as
///    no active tab.
/// 2. Otherwise, of the first window holding a tab in `directory`, the first of
///    those tabs in `recency[w]`, that window's tab indices with the most recently
///    selected first. Tabs `recency[w]` does not list, and every tab when it is
///    missing, rank after the listed ones, in tab order.
///
/// Empty recency is therefore correct at launch: §3 starts it with the active tab
/// first, which never matters to rule 2, because rule 2 runs only when no window's
/// active tab is in `directory`. It picks the saved project state, and §6's tab to
/// focus. Directories compare as strings, since both sources write canonical absolute paths:
/// core's captures, and the live directories a front-end's Open Folder query feeds.
#[must_use]
pub fn project_tab(
    state: &WindowState,
    recency: &[Vec<usize>],
    directory: &str,
) -> Option<(usize, usize)> {
    if directory.is_empty() {
        return None;
    }
    let in_directory = |window: &Window, t: usize| {
        window
            .tabs
            .get(t)
            .is_some_and(|tab| tab.directory == directory)
    };

    let active = state
        .windows
        .iter()
        .enumerate()
        .find(|(_, window)| in_directory(window, window.active_tab));
    if let Some((w, window)) = active {
        return Some((w, window.active_tab));
    }

    let (w, window) = state
        .windows
        .iter()
        .enumerate()
        .find(|(_, window)| window.tabs.iter().any(|tab| tab.directory == directory))?;
    let listed = recency.get(w).map_or(&[][..], Vec::as_slice);
    listed
        .iter()
        .copied()
        .find(|&t| in_directory(window, t))
        .or_else(|| (0..window.tabs.len()).find(|&t| in_directory(window, t)))
        .map(|t| (w, t))
}

/// The project state of every distinct non-empty directory with a tab open in
/// `state`, in order of first appearance (window order, then tab order). Each is
/// the tab [`project_tab`] picks, with the frame of the window it came from.
#[must_use]
pub fn project_states(state: &WindowState, recency: &[Vec<usize>]) -> Vec<(String, ProjectState)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tab in state.windows.iter().flat_map(|w| &w.tabs) {
        // `project_tab` gives an empty tab's `""` no project state.
        let directory = tab.directory.as_str();
        if !seen.insert(directory) {
            continue;
        }
        if let Some((w, t)) = project_tab(state, recency, directory) {
            let window = &state.windows[w];
            out.push((
                directory.to_owned(),
                ProjectState {
                    frame: Some(window.frame),
                    tab: window.tabs[t].content.clone(),
                },
            ));
        }
    }
    out
}

/// `content` as §5 restores it, ahead of [`tab_rebuild_spec`].
///
/// - An edit pane whose non-empty `path` is not an existing regular file, and a
///   preview pane whose source is not one, become an empty edit pane in the same
///   position, which saves nothing, `in_place` included. A terminal pane and an
///   empty-path edit pane are kept: a terminal falls back to the tab's cwd in
///   [`crate::WolfCore::rebuild_layout`].
/// - `zoomed` is dropped when it names a replaced pane or an out-of-range one,
///   when it names a pane of a lone-pane root with no open drawer, where it would
///   hide nothing, when it names a drawer that is not open, and when there is no
///   root.
/// - `focused` is dropped when it names an out-of-range pane or a drawer that is
///   not open, or when there is no root. A replaced pane keeps the focus.
///
/// A zoom is dropped only on a pane this replaced, never on one saved with an
/// empty path, since that pane restores as it was saved.
#[must_use]
pub fn restored_tab(content: &TabContent) -> TabContent {
    let mut out = content.clone();
    let Some(root) = out.root.as_mut() else {
        out.focused = None;
        out.zoomed = None;
        return out;
    };
    let mut replaced = Vec::new();
    let count = replace_missing(root, 0, &mut replaced);
    let drawer_open = out.drawer.is_some_and(|d| d.open);
    let names_something = |r: PaneRef| match r {
        PaneRef::Pane(i) => i < count,
        PaneRef::Drawer => drawer_open,
    };
    out.focused = out.focused.filter(|&r| names_something(r));
    out.zoomed = out.zoomed.filter(|&r| {
        names_something(r)
            && match r {
                PaneRef::Pane(i) => !replaced.contains(&i) && (count > 1 || drawer_open),
                PaneRef::Drawer => true,
            }
    });
    out
}

/// Replaces each unrestorable pane under `node` with an empty edit pane, pushing
/// its depth-first index, counted from `first`, onto `replaced`. Returns the index
/// after the last pane under `node`.
fn replace_missing(node: &mut Node, first: usize, replaced: &mut Vec<usize>) -> usize {
    match node {
        Node::Pane(pane) => {
            let missing = match pane {
                Pane::Edit { path, .. } => !path.is_empty() && !Path::new(path).is_file(),
                Pane::Preview { path, .. } => !Path::new(path).is_file(),
                Pane::Terminal { .. } => false,
            };
            if missing {
                *pane = Pane::Edit {
                    path: String::new(),
                    cursor: None,
                    top_line: None,
                    in_place: false,
                    theme: PreviewTheme::Traditional,
                };
                replaced.push(first);
            }
            first + 1
        }
        Node::Layout(layout) => layout
            .children
            .iter_mut()
            .fold(first, |next, child| replace_missing(child, next, replaced)),
    }
}

/// Renders `content`'s root into the JSON string `runtime/nvim/init.lua`'s
/// `_G.wolf_rebuild_layout` decodes, or `None` when there is no root.
///
/// It renders the tab as is, checking no file: pass it [`restored_tab`]'s output.
/// An edit leaf carries its `cursor` and `top_line`, which the helper applies with
/// the line clamped to the buffer. The leaf `zoomed` names is marked zoomed, and the
/// leaf `focused` names carries `"focused": true`, which no other leaf carries. A zoom
/// or a focus on the drawer marks no leaf.
///
/// Leaves are emitted in depth-first order, the order
/// [`crate::WolfCore::rebuild_layout`] returns window handles in. Total: a
/// serialization error renders `"{}"`, which `init.lua`'s `pcall(vim.json.decode, …)`
/// path turns into a no-op rebuild.
#[must_use]
pub fn tab_rebuild_spec(content: &TabContent) -> Option<String> {
    let root = content.root.as_ref()?;
    let pane_index = |r: Option<PaneRef>| match r {
        Some(PaneRef::Pane(i)) => Some(i),
        _ => None,
    };
    let marks = LeafMarks {
        zoomed: pane_index(content.zoomed),
        focused: pane_index(content.focused),
    };
    let mut next = 0;
    let value = node_spec(root, marks, &mut next);
    Some(serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_owned()))
}

/// The depth-first indices of the leaves the rebuild document marks.
#[derive(Clone, Copy)]
struct LeafMarks {
    zoomed: Option<usize>,
    focused: Option<usize>,
}

/// The rebuild document of `node`, numbering its leaves from `*next` and marking
/// the leaves at `marks`' depth-first indices.
fn node_spec(node: &Node, marks: LeafMarks, next: &mut usize) -> serde_json::Value {
    match node {
        Node::Pane(pane) => {
            let z = marks.zoomed == Some(*next);
            let focused = marks.focused == Some(*next);
            *next += 1;
            let mut leaf = match pane {
                Pane::Edit {
                    path,
                    cursor,
                    top_line,
                    ..
                } => leaf_spec(path, false, false, z, *cursor, *top_line),
                Pane::Preview { path, .. } => leaf_spec(path, true, false, z, None, None),
                Pane::Terminal { path, .. } => leaf_spec(path, false, true, z, None, None),
            };
            if let Some(map) = leaf.as_object_mut() {
                if focused {
                    map.insert("focused".to_owned(), serde_json::Value::Bool(true));
                }
                if let Pane::Terminal { number, name, .. } = pane {
                    if let Some(number) = number {
                        map.insert("number".to_owned(), serde_json::Value::from(*number));
                    }
                    if let Some(name) = name {
                        map.insert("name".to_owned(), serde_json::Value::from(name.as_str()));
                    }
                }
            }
            leaf
        }
        Node::Layout(layout) => {
            let children = layout
                .children
                .iter()
                .map(|child| node_spec(child, marks, next))
                .collect();
            layout_spec(layout.orientation, &layout.weights, children)
        }
    }
}

/// One leaf of the rebuild document: `leaf`, `path`, `preview`, `terminal` and
/// `zoomed` always, plus `"cursor": {"line", "col"}` and `"top_line"` only when
/// they are `Some`, so a document with neither is the one `init.lua` has always
/// read. [`node_spec`] adds `"focused"` to the focused leaf.
fn leaf_spec(
    path: &str,
    preview: bool,
    terminal: bool,
    zoomed: bool,
    cursor: Option<Cursor>,
    top_line: Option<u32>,
) -> serde_json::Value {
    let mut leaf = serde_json::json!({
        "leaf": true,
        "path": path,
        "preview": preview,
        "terminal": terminal,
        "zoomed": zoomed,
    });
    if let Some(map) = leaf.as_object_mut() {
        if let Some(cursor) = cursor {
            map.insert(
                "cursor".to_owned(),
                serde_json::json!({ "line": cursor.line, "col": cursor.col }),
            );
        }
        if let Some(top_line) = top_line {
            map.insert("top_line".to_owned(), serde_json::Value::from(top_line));
        }
    }
    leaf
}

/// One split of the rebuild document: `orientation` as `"v"` for
/// [`PaneOrientation::Vertical`] (side by side) or `"h"` for
/// [`PaneOrientation::Horizontal`] (stacked), `weights`, and `children`.
///
/// A non-finite weight is emitted as `0.0`: `serde_json::Number::from_f64` rejects
/// NaN and ±inf, and an unsanitized value would silently become `null` and change
/// the document's shape. The substitution is cosmetic, since `wolf_rebuild_layout`
/// builds the window count and topology only and never reads `weights`.
fn layout_spec(
    orientation: PaneOrientation,
    weights: &[f64],
    children: Vec<serde_json::Value>,
) -> serde_json::Value {
    let tag = match orientation {
        PaneOrientation::Vertical => "v",
        PaneOrientation::Horizontal => "h",
    };
    let weights: Vec<serde_json::Value> = weights
        .iter()
        .map(|w| serde_json::Value::from(if w.is_finite() { *w } else { 0.0 }))
        .collect();
    serde_json::json!({
        "orientation": tag,
        "weights": weights,
        "children": children,
    })
}

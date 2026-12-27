//! The methods of the saved-state readers: [`FfiAppState`] and the windows, tabs and nodes it
//! vends, [`FfiProjectState`] and [`FfiProjectTab`], and their packing helpers.

use crate::discriminants::{orientation, pane_kind, pane_ref, sidebar_mode, tristate};
use crate::{
    empty_edit_pane, guarded, FfiAppNode, FfiAppState, FfiAppTab, FfiAppWindow, FfiProjectState,
    FfiProjectTab,
};
use wolf_core::app_state as app;
use wolf_core::TabId;

/// The `pane_ref` discriminant and index of `r`.
fn pane_ref_to_ffi(r: Option<app::PaneRef>) -> (u8, u32) {
    match r {
        None => (pane_ref::NONE, 0),
        Some(app::PaneRef::Pane(i)) => (pane_ref::PANE, u32::try_from(i).unwrap_or(u32::MAX)),
        Some(app::PaneRef::Drawer) => (pane_ref::DRAWER, 0),
    }
}

/// The `tristate` discriminant of `value`.
fn tristate_of(value: Option<bool>) -> u8 {
    match value {
        None => tristate::UNSET,
        Some(false) => tristate::OFF,
        Some(true) => tristate::ON,
    }
}

impl FfiProjectTab {
    /// Whether a tab is open on the directory.
    #[must_use]
    pub fn found(&self) -> bool {
        guarded(None, false, || self.found.is_some())
    }

    /// The window's index, 0 when not found.
    #[must_use]
    pub fn window(&self) -> u32 {
        guarded(None, 0, || {
            self.found
                .map_or(0, |(w, _)| u32::try_from(w).unwrap_or(u32::MAX))
        })
    }

    /// The tab's index in that window, 0 when not found.
    #[must_use]
    pub fn tab(&self) -> u32 {
        guarded(None, 0, || {
            self.found
                .map_or(0, |(_, t)| u32::try_from(t).unwrap_or(u32::MAX))
        })
    }
}

impl FfiAppState {
    /// The saved windows, frontmost first.
    #[must_use]
    pub fn windows(&self) -> Vec<FfiAppWindow> {
        guarded(None, Vec::new(), || self.windows.clone())
    }
}

impl FfiAppWindow {
    /// The window's ID, lowercase.
    #[must_use]
    pub fn id(&self) -> String {
        guarded(None, String::new(), || self.window.id.to_string())
    }

    /// Whether the frame carries a position.
    #[must_use]
    pub fn has_position(&self) -> bool {
        guarded(None, false, || {
            self.window.frame.x.is_some() && self.window.frame.y.is_some()
        })
    }

    /// The origin's x coordinate, 0 without a position.
    #[must_use]
    pub fn x(&self) -> f64 {
        guarded(None, 0.0, || self.window.frame.x.unwrap_or(0.0))
    }

    /// The origin's y coordinate, 0 without a position.
    #[must_use]
    pub fn y(&self) -> f64 {
        guarded(None, 0.0, || self.window.frame.y.unwrap_or(0.0))
    }

    /// The width.
    #[must_use]
    pub fn width(&self) -> f64 {
        guarded(None, 0.0, || self.window.frame.width)
    }

    /// The height.
    #[must_use]
    pub fn height(&self) -> f64 {
        guarded(None, 0.0, || self.window.frame.height)
    }

    /// The index of the selected tab.
    #[must_use]
    pub fn active_tab(&self) -> u32 {
        guarded(None, 0, || {
            u32::try_from(self.window.active_tab).unwrap_or(u32::MAX)
        })
    }

    /// Whether the window was minimized.
    #[must_use]
    pub fn minimized(&self) -> bool {
        guarded(None, false, || self.window.minimized)
    }

    /// The window's tabs, in tab-bar order.
    #[must_use]
    pub fn tabs(&self) -> Vec<FfiAppTab> {
        guarded(None, Vec::new(), || {
            self.window
                .tabs
                .iter()
                .map(|tab| FfiAppTab {
                    id: Some(tab.id),
                    directory: tab.directory.clone(),
                    content: tab.content.clone(),
                })
                .collect()
        })
    }
}

impl FfiAppTab {
    /// A tab with no ID, no directory and nothing to restore.
    pub(crate) fn empty() -> Self {
        Self {
            id: None,
            directory: String::new(),
            content: app::TabContent::default(),
        }
    }

    /// The tab's ID, lowercase; `""` for a project state's tab, which has none.
    #[must_use]
    pub fn id(&self) -> String {
        guarded(None, String::new(), || {
            self.id.map(|id| id.to_string()).unwrap_or_default()
        })
    }

    /// The tab's directory, `""` for an empty tab.
    #[must_use]
    pub fn directory(&self) -> String {
        guarded(None, String::new(), || self.directory.clone())
    }

    /// Whether the tab has a root.
    #[must_use]
    pub fn has_root(&self) -> bool {
        guarded(None, false, || self.content.root.is_some())
    }

    /// The root node, or an empty edit pane when there is none.
    #[must_use]
    pub fn root(&self) -> FfiAppNode {
        guarded(None, FfiAppNode::empty(), || FfiAppNode {
            node: self
                .content
                .root
                .clone()
                .unwrap_or_else(|| app::Node::Pane(empty_edit_pane())),
        })
    }

    /// The `pane_ref` discriminant of `focused`.
    #[must_use]
    pub fn focused_kind(&self) -> u8 {
        guarded(None, pane_ref::NONE, || {
            pane_ref_to_ffi(self.content.focused).0
        })
    }

    /// The pane index of `focused`, 0 unless it is a pane.
    #[must_use]
    pub fn focused_index(&self) -> u32 {
        guarded(None, 0, || pane_ref_to_ffi(self.content.focused).1)
    }

    /// The `pane_ref` discriminant of `zoomed`.
    #[must_use]
    pub fn zoomed_kind(&self) -> u8 {
        guarded(None, pane_ref::NONE, || {
            pane_ref_to_ffi(self.content.zoomed).0
        })
    }

    /// The pane index of `zoomed`, 0 unless it is a pane.
    #[must_use]
    pub fn zoomed_index(&self) -> u32 {
        guarded(None, 0, || pane_ref_to_ffi(self.content.zoomed).1)
    }

    /// Whether the sidebar is visible.
    #[must_use]
    pub fn sidebar_visible(&self) -> bool {
        guarded(None, false, || self.content.sidebar.visible)
    }

    /// The `sidebar_mode` discriminant of the sidebar's mode.
    #[must_use]
    pub fn sidebar_mode(&self) -> u8 {
        guarded(None, sidebar_mode::UNSET, || {
            match self.content.sidebar.mode {
                None => sidebar_mode::UNSET,
                Some(app::SidebarMode::Tree) => sidebar_mode::TREE,
                Some(app::SidebarMode::Search) => sidebar_mode::SEARCH,
            }
        })
    }

    /// Whether the search query was saved.
    #[must_use]
    pub fn has_query(&self) -> bool {
        guarded(None, false, || self.content.sidebar.query.is_some())
    }

    /// The search query, `""` when none was saved.
    #[must_use]
    pub fn query(&self) -> String {
        guarded(None, String::new(), || {
            self.content.sidebar.query.clone().unwrap_or_default()
        })
    }

    /// The `tristate` of the case-sensitivity toggle.
    #[must_use]
    pub fn case_sensitive(&self) -> u8 {
        guarded(None, tristate::UNSET, || {
            tristate_of(self.content.sidebar.case_sensitive)
        })
    }

    /// The `tristate` of the regex toggle.
    #[must_use]
    pub fn use_regex(&self) -> u8 {
        guarded(None, tristate::UNSET, || {
            tristate_of(self.content.sidebar.use_regex)
        })
    }

    /// The `tristate` of the all-files toggle.
    #[must_use]
    pub fn all_files(&self) -> u8 {
        guarded(None, tristate::UNSET, || {
            tristate_of(self.content.sidebar.all_files)
        })
    }

    /// Whether the drawer was saved.
    #[must_use]
    pub fn has_drawer(&self) -> bool {
        guarded(None, false, || self.content.drawer.is_some())
    }

    /// Whether the drawer is open, `false` when none was saved.
    #[must_use]
    pub fn drawer_open(&self) -> bool {
        guarded(None, false, || self.content.drawer.is_some_and(|d| d.open))
    }

    /// The drawer's share of the pane area's height, 0 when none was saved.
    #[must_use]
    pub fn drawer_share(&self) -> f64 {
        guarded(None, 0.0, || self.content.drawer.map_or(0.0, |d| d.share))
    }

    /// The tab as [`app::restored_tab`] restores it, with the same ID and directory: a
    /// missing file becomes an empty pane in place, and a zoom on it is dropped.
    #[must_use]
    pub fn restored(&self) -> FfiAppTab {
        guarded(None, FfiAppTab::empty(), || FfiAppTab {
            id: self.id,
            directory: self.directory.clone(),
            content: app::restored_tab(&self.content),
        })
    }

    /// An owned copy of the tab as saved, which a launch keeps to hand core as its seed through
    /// [`WolfCoreHandle::seed_tab`](crate::WolfCoreHandle::seed_tab).
    #[must_use]
    pub fn owned(&self) -> FfiAppTab {
        guarded(None, FfiAppTab::empty(), || self.clone())
    }

    /// A tab of `tab`'s ID, directory and content.
    pub(crate) fn from_tab(tab: app::Tab) -> Self {
        Self {
            id: Some(tab.id),
            directory: tab.directory,
            content: tab.content,
        }
    }

    /// The tab this is, as [`app::Tab`], with a fresh ID when it has none.
    pub(crate) fn to_tab(&self) -> app::Tab {
        app::Tab {
            id: self.id.unwrap_or_else(TabId::random),
            directory: self.directory.clone(),
            content: self.content.clone(),
        }
    }
}

impl FfiAppNode {
    /// An edit pane on no file, as a tab with no tree restores.
    fn empty() -> Self {
        Self {
            node: app::Node::Pane(empty_edit_pane()),
        }
    }

    /// The pane, when this node is one.
    fn pane(&self) -> Option<&app::Pane> {
        match &self.node {
            app::Node::Pane(pane) => Some(pane),
            app::Node::Layout(_) => None,
        }
    }

    /// The layout, when this node is one.
    fn layout(&self) -> Option<&app::Layout> {
        match &self.node {
            app::Node::Layout(layout) => Some(layout),
            app::Node::Pane(_) => None,
        }
    }

    /// The edit pane's cursor and top line, when this node is an edit pane.
    fn edit(&self) -> (Option<app::Cursor>, Option<u32>) {
        match self.pane() {
            Some(app::Pane::Edit {
                cursor, top_line, ..
            }) => (*cursor, *top_line),
            _ => (None, None),
        }
    }

    /// The preview pane's scroll, when this node is a preview pane.
    fn preview_scroll(&self) -> Option<f64> {
        match self.pane() {
            Some(app::Pane::Preview { scroll, .. }) => *scroll,
            _ => None,
        }
    }

    /// Whether this node is a pane (vs. a layout).
    #[must_use]
    pub fn is_pane(&self) -> bool {
        guarded(None, false, || self.pane().is_some())
    }

    /// The pane's `pane_kind` discriminant, `EDIT` for a layout.
    #[must_use]
    pub fn kind(&self) -> u8 {
        guarded(None, pane_kind::EDIT, || match self.pane() {
            Some(app::Pane::Preview { .. }) => pane_kind::PREVIEW,
            Some(app::Pane::Terminal { .. }) => pane_kind::TERMINAL,
            Some(app::Pane::Edit { .. }) | None => pane_kind::EDIT,
        })
    }

    /// The pane's path, `""` for a layout.
    #[must_use]
    pub fn path(&self) -> String {
        guarded(None, String::new(), || {
            self.pane().map(|p| p.path().to_owned()).unwrap_or_default()
        })
    }

    /// Whether the edit pane's cursor was saved.
    #[must_use]
    pub fn has_cursor(&self) -> bool {
        guarded(None, false, || self.edit().0.is_some())
    }

    /// The cursor's 1-based line.
    #[must_use]
    pub fn cursor_line(&self) -> u32 {
        guarded(None, 0, || self.edit().0.map_or(0, |c| c.line))
    }

    /// The cursor's 0-based byte column.
    #[must_use]
    pub fn cursor_col(&self) -> u32 {
        guarded(None, 0, || self.edit().0.map_or(0, |c| c.col))
    }

    /// Whether the edit pane's top line was saved.
    #[must_use]
    pub fn has_top_line(&self) -> bool {
        guarded(None, false, || self.edit().1.is_some())
    }

    /// The 1-based first visible line.
    #[must_use]
    pub fn top_line(&self) -> u32 {
        guarded(None, 0, || self.edit().1.unwrap_or(0))
    }

    /// Whether the edit pane edits in place; `false` for any other node.
    #[must_use]
    pub fn in_place(&self) -> bool {
        guarded(None, false, || {
            matches!(self.pane(), Some(app::Pane::Edit { in_place: true, .. }))
        })
    }

    /// Whether the preview pane's scroll was saved.
    #[must_use]
    pub fn has_scroll(&self) -> bool {
        guarded(None, false, || self.preview_scroll().is_some())
    }

    /// The preview pane's scroll fraction.
    #[must_use]
    pub fn scroll(&self) -> f64 {
        guarded(None, 0.0, || self.preview_scroll().unwrap_or(0.0))
    }

    /// The layout's `orientation` discriminant, 0 for a pane.
    #[must_use]
    pub fn orientation(&self) -> u8 {
        guarded(None, orientation::HORIZONTAL, || {
            match self.layout().map(|l| l.orientation) {
                Some(app::PaneOrientation::Vertical) => orientation::VERTICAL,
                _ => orientation::HORIZONTAL,
            }
        })
    }

    /// The layout's child count, 0 for a pane.
    #[must_use]
    pub fn child_count(&self) -> u32 {
        guarded(None, 0, || {
            self.layout()
                .map_or(0, |l| u32::try_from(l.children.len()).unwrap_or(u32::MAX))
        })
    }

    /// The weight of child `index`, 0.0 out of range.
    #[must_use]
    pub fn weight(&self, index: u32) -> f64 {
        guarded(None, 0.0, || {
            self.layout()
                .and_then(|l| l.weights.get(index as usize).copied())
                .unwrap_or(0.0)
        })
    }

    /// Child `index`, an empty edit pane out of range.
    #[must_use]
    pub fn child(&self, index: u32) -> FfiAppNode {
        guarded(None, FfiAppNode::empty(), || FfiAppNode {
            node: self
                .layout()
                .and_then(|l| l.children.get(index as usize).cloned())
                .unwrap_or_else(|| app::Node::Pane(empty_edit_pane())),
        })
    }
}

impl FfiProjectState {
    /// The answer for no saved state.
    pub(crate) fn empty() -> Self {
        Self {
            directory: String::new(),
            state: None,
        }
    }

    /// Whether the directory has a project state.
    #[must_use]
    pub fn found(&self) -> bool {
        guarded(None, false, || self.state.is_some())
    }

    /// The stored frame, if any.
    fn frame(&self) -> Option<app::Frame> {
        self.state.as_ref().and_then(|s| s.frame)
    }

    /// Whether the stored frame carries a position.
    #[must_use]
    pub fn has_position(&self) -> bool {
        guarded(None, false, || {
            self.frame().is_some_and(|f| f.x.is_some() && f.y.is_some())
        })
    }

    /// The stored origin's x coordinate, 0 without a position.
    #[must_use]
    pub fn x(&self) -> f64 {
        guarded(None, 0.0, || self.frame().and_then(|f| f.x).unwrap_or(0.0))
    }

    /// The stored origin's y coordinate, 0 without a position.
    #[must_use]
    pub fn y(&self) -> f64 {
        guarded(None, 0.0, || self.frame().and_then(|f| f.y).unwrap_or(0.0))
    }

    /// The stored width.
    #[must_use]
    pub fn width(&self) -> f64 {
        guarded(None, 0.0, || self.frame().map_or(0.0, |f| f.width))
    }

    /// The stored height.
    #[must_use]
    pub fn height(&self) -> f64 {
        guarded(None, 0.0, || self.frame().map_or(0.0, |f| f.height))
    }

    /// The stored tab, whose directory is the one asked for.
    #[must_use]
    pub fn tab(&self) -> FfiAppTab {
        guarded(None, FfiAppTab::empty(), || FfiAppTab {
            id: None,
            directory: self.directory.clone(),
            content: self
                .state
                .as_ref()
                .map(|s| s.tab.clone())
                .unwrap_or_default(),
        })
    }
}

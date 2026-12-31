//! The methods of the pane layout [`FfiPaneLayout`], and of the per-window and per-pane readers
//! [`FfiLayoutIntent`], [`FfiWinInfo`], [`FfiPaneStatus`], [`FfiWinBuffer`] and
//! [`FfiWindowCursor`], and a pane drag's [`FfiDropTarget`].

use crate::discriminants::{focus_dir, intent_kind, orientation, pane_edge, restore_phase};
use crate::{
    guarded, FfiDropTarget, FfiLayoutIntent, FfiPaneLayout, FfiPaneStatus, FfiWinBuffer,
    FfiWinInfo, FfiWindowCursor,
};
use std::sync::Arc;
use wolf_core::{
    DropTarget, EditMode, FocusDir, LayoutIntent, LayoutNode, PaneBinding, PaneEdge, PaneLayout,
    PaneStatus, RestorePhase, SplitOrientation, WinInfo,
};

/// The `orientation` discriminant of `o`.
fn orientation_to_ffi(o: SplitOrientation) -> u8 {
    match o {
        SplitOrientation::Horizontal => orientation::HORIZONTAL,
        SplitOrientation::Vertical => orientation::VERTICAL,
    }
}

/// The `pane_edge` discriminant of `edge`.
fn pane_edge_to_ffi(edge: PaneEdge) -> u8 {
    match edge {
        PaneEdge::Left => pane_edge::LEFT,
        PaneEdge::Right => pane_edge::RIGHT,
        PaneEdge::Top => pane_edge::TOP,
        PaneEdge::Bottom => pane_edge::BOTTOM,
    }
}

/// The edge `pane_edge` discriminant `edge` names; `None` for an unknown one.
pub(crate) fn pane_edge_from_ffi(edge: u8) -> Option<PaneEdge> {
    match edge {
        pane_edge::LEFT => Some(PaneEdge::Left),
        pane_edge::RIGHT => Some(PaneEdge::Right),
        pane_edge::TOP => Some(PaneEdge::Top),
        pane_edge::BOTTOM => Some(PaneEdge::Bottom),
        _ => None,
    }
}

impl FfiDropTarget {
    /// No target: not `found`, and every other field `0`.
    pub(crate) fn none() -> Self {
        Self {
            found: false,
            pane: 0,
            edge: 0,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }
    }

    /// Flattens core's drop target, `None` for no target.
    pub(crate) fn from_target(target: Option<DropTarget>) -> Self {
        target.map_or_else(Self::none, |t| Self {
            found: true,
            pane: t.pane,
            edge: pane_edge_to_ffi(t.edge),
            x: t.rect.x,
            y: t.rect.y,
            w: t.rect.w,
            h: t.rect.h,
        })
    }
}

impl FfiPaneLayout {
    /// Wraps a published layout.
    pub(crate) fn new(layout: Arc<PaneLayout>) -> Self {
        Self { layout }
    }

    /// The layout with no tree, version `0`, a gone core's.
    pub(crate) fn empty() -> Self {
        Self::new(Arc::new(PaneLayout::default()))
    }

    /// Calls `visit` on each node of the tree in pre-order, a split before its children, with
    /// the node's weight in its parent split, `1` for the root.
    fn walk(&self, mut visit: impl FnMut(&LayoutNode, f64)) {
        fn go(node: &LayoutNode, weight: f64, visit: &mut impl FnMut(&LayoutNode, f64)) {
            visit(node, weight);
            if let LayoutNode::Split {
                weights, children, ..
            } = node
            {
                for (i, child) in children.iter().enumerate() {
                    go(child, weights.get(i).copied().unwrap_or(0.0), visit);
                }
            }
        }
        if let Some(root) = &self.layout.root {
            go(root, 1.0, &mut visit);
        }
    }

    /// One value per bound pane, in the layout's order.
    fn per_pane<T>(&self, value: impl Fn(&PaneBinding) -> T) -> Vec<T> {
        self.layout.panes.iter().map(value).collect()
    }

    /// `0` before anything is published, then one more per published change.
    #[must_use]
    pub fn version(&self) -> u64 {
        guarded(None, 0, || self.layout.version)
    }

    /// Per tree node in pre-order: a leaf's pane id, `0` for a split. Empty with no tree.
    #[must_use]
    pub fn node_panes(&self) -> Vec<u64> {
        guarded(None, Vec::new(), || {
            let mut out = Vec::new();
            self.walk(|node, _| {
                out.push(match node {
                    LayoutNode::Leaf(id) => *id,
                    LayoutNode::Split { .. } => 0,
                });
            });
            out
        })
    }

    /// Per tree node in pre-order: a split's `orientation` discriminant, `0` for a leaf.
    #[must_use]
    pub fn node_orientations(&self) -> Vec<u8> {
        guarded(None, Vec::new(), || {
            let mut out = Vec::new();
            self.walk(|node, _| {
                out.push(match node {
                    LayoutNode::Leaf(_) => 0,
                    LayoutNode::Split { orientation, .. } => orientation_to_ffi(*orientation),
                });
            });
            out
        })
    }

    /// Per tree node in pre-order: a split's child count, `0` for a leaf.
    #[must_use]
    pub fn node_children(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || {
            let mut out = Vec::new();
            self.walk(|node, _| {
                out.push(match node {
                    LayoutNode::Leaf(_) => 0,
                    LayoutNode::Split { children, .. } => {
                        u32::try_from(children.len()).unwrap_or(u32::MAX)
                    }
                });
            });
            out
        })
    }

    /// Per tree node in pre-order: its weight in its parent split, `1` for the root.
    #[must_use]
    pub fn node_weights(&self) -> Vec<f64> {
        guarded(None, Vec::new(), || {
            let mut out = Vec::new();
            self.walk(|_, weight| out.push(weight));
            out
        })
    }

    /// The drawer's pane id, `0` while the drawer is closed.
    #[must_use]
    pub fn drawer(&self) -> u64 {
        guarded(None, 0, || self.layout.drawer.unwrap_or(0))
    }

    /// The active pane's id, `0` for none.
    #[must_use]
    pub fn active(&self) -> u64 {
        guarded(None, 0, || self.layout.active.unwrap_or(0))
    }

    /// The zoomed pane's id, `0` for none.
    #[must_use]
    pub fn zoomed(&self) -> u64 {
        guarded(None, 0, || self.layout.zoomed.unwrap_or(0))
    }

    /// The drawer's share of the pane area's height.
    #[must_use]
    pub fn drawer_share(&self) -> f64 {
        guarded(None, 0.0, || self.layout.drawer_share)
    }

    /// Per bound pane, the tree's leaves depth-first then the drawer: its id.
    #[must_use]
    pub fn pane_ids(&self) -> Vec<u64> {
        guarded(None, Vec::new(), || self.per_pane(|p| p.id))
    }

    /// Per bound pane: its Neovim window.
    #[must_use]
    pub fn pane_wins(&self) -> Vec<i64> {
        guarded(None, Vec::new(), || self.per_pane(|p| p.win))
    }

    /// Per bound pane: its window's grid, `0` before a flush reports it.
    #[must_use]
    pub fn pane_grids(&self) -> Vec<u64> {
        guarded(None, Vec::new(), || self.per_pane(|p| p.grid.unwrap_or(0)))
    }

    /// Per bound pane: the terminal session its window shows, `0` for an editor pane.
    #[must_use]
    pub fn pane_terminals(&self) -> Vec<u64> {
        guarded(None, Vec::new(), || {
            self.per_pane(|p| p.terminal.map_or(0, |t| t.0))
        })
    }

    /// Per bound pane: its preview theme's [`wolf_core::PreviewTheme::name`], `""` until it first
    /// shows a page or a restore gives it a theme.
    #[must_use]
    pub fn pane_themes(&self) -> Vec<String> {
        guarded(None, Vec::new(), || {
            self.per_pane(|p| p.theme.map_or_else(String::new, |t| t.name().to_owned()))
        })
    }

    /// The default theme's [`wolf_core::PreviewTheme::name`], as core last read or set it, which
    /// a front-end shows for a pane with no theme; `""` until core has read it.
    #[must_use]
    pub fn default_theme(&self) -> String {
        guarded(None, String::new(), || {
            self.layout
                .default_theme
                .map_or_else(String::new, |t| t.name().to_owned())
        })
    }

    /// Per bound pane: whether it is an edit pane that edits in place, by its
    /// [`wolf_core::PaneBinding::edit_mode`].
    #[must_use]
    pub fn pane_in_place(&self) -> Vec<bool> {
        guarded(None, Vec::new(), || {
            self.per_pane(|p| p.edit_mode == Some(EditMode::InPlace))
        })
    }

    /// Every theme a preview pane may take, Traditional first, by
    /// [`wolf_core::PreviewTheme::name`].
    #[must_use]
    pub fn theme_names(&self) -> Vec<String> {
        guarded(None, Vec::new(), || {
            self.layout
                .themes()
                .iter()
                .map(|t| t.name().to_owned())
                .collect()
        })
    }

    /// Every theme a preview pane may take, Traditional first, by
    /// [`wolf_core::PreviewTheme::title`], the display name a picker shows.
    #[must_use]
    pub fn theme_titles(&self) -> Vec<String> {
        guarded(None, Vec::new(), || {
            self.layout
                .themes()
                .iter()
                .map(|t| t.title().to_owned())
                .collect()
        })
    }

    /// Where the restore of a saved tab stands, a `restore_phase` discriminant.
    #[must_use]
    pub fn restore(&self) -> u8 {
        guarded(None, restore_phase::NONE, || match self.layout.restore {
            RestorePhase::None => restore_phase::NONE,
            RestorePhase::Waiting => restore_phase::WAITING,
            RestorePhase::AwaitingDrawer => restore_phase::AWAITING_DRAWER,
            RestorePhase::AwaitingZoom => restore_phase::AWAITING_ZOOM,
            RestorePhase::Restored => restore_phase::RESTORED,
            RestorePhase::Failed => restore_phase::FAILED,
        })
    }
}

impl FfiLayoutIntent {
    /// The intent kind (`intent_kind::SPLIT` / `FOCUS_DIR` / `DRAWER_OPEN`).
    #[must_use]
    pub fn kind(&self) -> u8 {
        guarded(None, 0, || self.kind)
    }

    /// For a SPLIT: the orientation (`orientation::HORIZONTAL` / `VERTICAL`); 0 for
    /// a FOCUS_DIR / DRAWER_OPEN.
    #[must_use]
    pub fn orientation(&self) -> u8 {
        guarded(None, 0, || self.orientation)
    }

    /// For a FOCUS_DIR: the direction (`focus_dir::LEFT` / `RIGHT` / `UP` /
    /// `DOWN`); 0 for a SPLIT / DRAWER_OPEN.
    #[must_use]
    pub fn dir(&self) -> u8 {
        guarded(None, 0, || self.dir)
    }

    /// The origin window handle (current before the split / when the chord fired);
    /// 0 for a DRAWER_OPEN.
    #[must_use]
    pub fn from(&self) -> i64 {
        guarded(None, 0, || self.from)
    }

    /// For a SPLIT: the new window handle; for a DRAWER_OPEN: the new drawer window
    /// handle; 0 for a FOCUS_DIR.
    #[must_use]
    pub fn win(&self) -> i64 {
        guarded(None, 0, || self.win)
    }

    /// Flattens a [`wolf_core::LayoutIntent`] into the bridge-friendly tagged
    /// struct, packing the discriminants from the [`intent_kind`] / [`orientation`]
    /// / [`focus_dir`] modules.
    pub(crate) fn from_intent(intent: LayoutIntent) -> Self {
        match intent {
            LayoutIntent::Split {
                orientation: o,
                from,
                win,
            } => Self {
                kind: intent_kind::SPLIT,
                orientation: orientation_to_ffi(o),
                dir: 0,
                from,
                win,
            },
            LayoutIntent::FocusDir { dir, from } => Self {
                kind: intent_kind::FOCUS_DIR,
                orientation: 0,
                dir: match dir {
                    FocusDir::Left => focus_dir::LEFT,
                    FocusDir::Right => focus_dir::RIGHT,
                    FocusDir::Up => focus_dir::UP,
                    FocusDir::Down => focus_dir::DOWN,
                },
                from,
                win: 0,
            },
            LayoutIntent::DrawerOpen { win } => Self {
                kind: intent_kind::DRAWER_OPEN,
                orientation: 0,
                dir: 0,
                from: 0,
                win,
            },
        }
    }
}

impl FfiWinInfo {
    /// The grid id this window draws into (`>= 2` for editor windows).
    #[must_use]
    pub fn grid(&self) -> u64 {
        guarded(None, 0, || self.grid)
    }

    /// The Neovim window handle, as an `i64`.
    #[must_use]
    pub fn win(&self) -> i64 {
        guarded(None, 0, || self.win)
    }

    /// Whether the window is currently hidden.
    #[must_use]
    pub fn hidden(&self) -> bool {
        guarded(None, false, || self.hidden)
    }

    /// Projects a [`wolf_core::WinInfo`]'s pane-relevant fields.
    pub(crate) fn from_win_info(info: &WinInfo) -> Self {
        Self {
            grid: info.grid,
            win: info.win,
            hidden: info.hidden,
        }
    }
}

impl FfiPaneStatus {
    /// The pane's [`PaneStatus::filename`].
    #[must_use]
    pub fn filename(&self) -> String {
        guarded(None, wolf_core::NO_NAME.to_string(), || {
            self.filename.clone()
        })
    }

    /// The pane's [`PaneStatus::display_path`].
    #[must_use]
    pub fn display_path(&self) -> String {
        guarded(None, String::new(), || self.display_path.clone())
    }

    /// The buffer's raw ABSOLUTE path (never relativized; empty for an unnamed
    /// buffer). The macOS front-end persists it as a pane-layout leaf path.
    #[must_use]
    pub fn abs_path(&self) -> String {
        guarded(None, String::new(), || self.abs_path.clone())
    }

    /// The empty-status fallback (`[No Name]` filename, empty display + abs path),
    /// used when the core has been shut down.
    pub(crate) fn empty() -> Self {
        Self::from_pane_status(PaneStatus {
            filename: wolf_core::NO_NAME.to_string(),
            display_path: String::new(),
            abs_path: String::new(),
        })
    }

    /// Projects a [`wolf_core::PaneStatus`] into the opaque bridge type.
    pub(crate) fn from_pane_status(status: PaneStatus) -> Self {
        Self {
            filename: status.filename,
            display_path: status.display_path,
            abs_path: status.abs_path,
        }
    }
}

impl FfiWinBuffer {
    /// Whether core's `win_buffers` map has the window.
    #[must_use]
    pub fn reported(&self) -> bool {
        guarded(None, false, || self.reported)
    }

    /// The buffer's absolute, canonical path; empty for an unnamed buffer and when
    /// the window is not reported.
    #[must_use]
    pub fn abs_path(&self) -> String {
        guarded(None, String::new(), || self.abs_path.clone())
    }

    /// The id of the terminal session the window shows, which makes its pane a terminal
    /// pane; `0` for none and when the window is not reported.
    #[must_use]
    pub fn terminal(&self) -> u64 {
        guarded(None, 0, || self.terminal)
    }

    /// The answer for an unknown window or a shut-down core.
    pub(crate) fn unreported() -> Self {
        Self {
            reported: false,
            abs_path: String::new(),
            terminal: 0,
        }
    }
}

impl FfiWindowCursor {
    /// Whether the window was found; every other field is `0` when not.
    #[must_use]
    pub fn found(&self) -> bool {
        guarded(None, false, || self.found)
    }

    /// The 1-based cursor line.
    #[must_use]
    pub fn line(&self) -> u32 {
        guarded(None, 0, || self.line)
    }

    /// The 0-based byte column of the cursor.
    #[must_use]
    pub fn col(&self) -> u32 {
        guarded(None, 0, || self.col)
    }

    /// The 1-based first visible line.
    #[must_use]
    pub fn top_line(&self) -> u32 {
        guarded(None, 0, || self.top_line)
    }
}

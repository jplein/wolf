//! The pure rules by which each core captures its tab for the window state of
//! `specs/application-state.md` §4: when a capture may run ([`may_capture`]), the tab it writes
//! ([`captured_tab`]), and the views a restored tab starts with ([`restored_views`]).
//!
//! No IO, no RPC and no lock: [`crate::WolfCore`] reads the published layout and the snapshot,
//! and hands them in.
//!
//! ## Every folder tab writes its root
//!
//! A tab's open files have no persistence channel of their own: they ride only inside its
//! root's panes. So every folder tab writes its root, a lone empty edit pane included, and
//! only an empty tab writes none. Restore skips the rebuild of a lone empty edit pane, which is
//! a content rule, and never gates on the number of leaves (`specs/pane-model.md`).
//!
//! ## All or nothing
//!
//! An empty path is a resolved answer, an unnamed buffer, while a leaf whose window is in
//! neither of the snapshot's window maps is not, so [`captured_tab`] refuses the whole capture
//! for one such leaf rather than writing it as `""`. A multi-leaf tree of empty panes is a
//! well-formed saved tab that restore rebuilds as it is, so writing an unread leaf as `""`
//! would save blank panes over the user's files; the refusal keeps the last good tab.

use std::collections::HashMap;

use crate::app_state::{
    Cursor, Drawer, Layout, Node, Pane, PaneOrientation, PaneRef, Sidebar, Tab, TabContent,
};
use crate::ids::TabId;
use crate::layout::SplitOrientation;
use crate::pane_model::{EditMode, LayoutNode, PaneId, PaneLayout, RestorePhase};

/// What one tree leaf's window holds, as the snapshot reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeafContent {
    /// An editor window on the buffer at this absolute path, `""` for an unnamed buffer.
    Edit(String),
    /// A Markdown preview of the source at this absolute path.
    Preview(String),
    /// A terminal pane whose shell is in `path`, `""` when it cannot be read, with the
    /// terminal's number and the name a person gave it.
    Terminal {
        /// The shell's directory.
        path: String,
        /// The terminal's number among those its session started.
        number: Option<u64>,
        /// The name a person gave the terminal; `None` for its default name.
        name: Option<String>,
    },
}

/// The last captured view of one tree leaf, which [`captured_tab`] writes into its pane.
///
/// Captured only at §4's moments, never continuously, so a saved pane carries the view of its
/// last capture rather than of the write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneView {
    /// An edit pane's cursor and 1-based first visible line.
    Edit {
        /// The cursor, as `nvim_win_get_cursor` reports it.
        cursor: Cursor,
        /// The 1-based first visible line.
        top_line: u32,
    },
    /// A preview pane's scroll, the fraction of the page's scrollable height above the
    /// viewport.
    Preview {
        /// From `0` to `1`.
        scroll: f64,
    },
}

/// Whether a core may capture its tab: Neovim is `alive`, the `restore` is neither waiting to
/// rebuild nor failed, and the tab has a folder or no `seed` with a directory.
///
/// Otherwise the tab writes what it last captured, else its seed. A dead or stalled Neovim's
/// windows are stale, a waiting restore has no tree of its own yet, a failed one keeps panes the
/// saved tab does not hold, and a tab restored empty because its folder was missing would write
/// over that folder's saved tab with an empty one.
#[must_use]
pub fn may_capture(
    alive: bool,
    restore: RestorePhase,
    has_folder: bool,
    seed: Option<&Tab>,
) -> bool {
    let restore_permits = match restore {
        RestorePhase::Waiting | RestorePhase::Failed => false,
        RestorePhase::None
        | RestorePhase::AwaitingDrawer
        | RestorePhase::AwaitingZoom
        | RestorePhase::Restored => true,
    };
    let seed_permits = has_folder || seed.is_none_or(|seed| seed.directory.is_empty());
    alive && restore_permits && seed_permits
}

/// The tab `id` that `layout` captures in `directory` with `sidebar`, each leaf's pane read from
/// `contents`, its view from `views`, and the theme of a preview or of an edit pane that edits in
/// place from its binding, Traditional for one with none; `None` with no tree, or with any tree
/// leaf missing from `contents`.
///
/// An empty `directory` is an empty tab, which writes its sidebar and no root, focus, zoom or
/// drawer, since §2 allows a null root only there. Any other tab writes its root, a lone empty
/// edit pane included; its focus and zoom by depth-first index, or as the drawer; and its
/// drawer, open or closed, with its share. The drawer is never a leaf, so it never enters the
/// root (`specs/terminal-panes.md`).
///
/// An edit leaf takes a [`PaneView::Edit`] and a preview leaf a [`PaneView::Preview`]; a view
/// of the other kind applies nothing, since the pane's kind changed after its capture. An edit
/// leaf writes `in_place`, and its theme, when its binding's `edit_mode` is
/// [`EditMode::InPlace`], so one no report has yet shown an edit pane writes neither. The weights
/// are copied verbatim: equal ones would re-centre every dragged divider at the next launch.
#[must_use]
pub fn captured_tab(
    id: TabId,
    directory: String,
    sidebar: Sidebar,
    layout: &PaneLayout,
    contents: &HashMap<PaneId, LeafContent>,
    views: &HashMap<PaneId, PaneView>,
) -> Option<Tab> {
    let tree = layout.root.as_ref()?;
    let root = saved_node(tree, layout, contents, views)?;
    let content = if directory.is_empty() {
        TabContent {
            root: None,
            focused: None,
            zoomed: None,
            sidebar,
            drawer: None,
            terminals: None,
        }
    } else {
        TabContent {
            root: Some(root),
            focused: pane_ref(tree, layout.drawer, layout.active),
            zoomed: pane_ref(tree, layout.drawer, layout.zoomed),
            sidebar,
            drawer: Some(Drawer {
                open: layout.drawer.is_some(),
                share: layout.drawer_share,
            }),
            terminals: None,
        }
    };
    Some(Tab {
        id,
        directory,
        content,
    })
}

/// The saved node of `node`, each edit leaf's mode read from `layout`, or `None` when a leaf
/// under it is missing from `contents`.
fn saved_node(
    node: &LayoutNode,
    layout: &PaneLayout,
    contents: &HashMap<PaneId, LeafContent>,
    views: &HashMap<PaneId, PaneView>,
) -> Option<Node> {
    match node {
        LayoutNode::Leaf(id) => {
            let view = views.get(id).copied();
            let pane = match contents.get(id)? {
                LeafContent::Terminal { path, number, name } => Pane::Terminal {
                    path: path.clone(),
                    number: *number,
                    name: name.clone(),
                },
                LeafContent::Preview(path) => Pane::Preview {
                    path: path.clone(),
                    scroll: match view {
                        Some(PaneView::Preview { scroll }) => Some(scroll),
                        _ => None,
                    },
                    theme: layout.pane(*id).and_then(|b| b.theme).unwrap_or_default(),
                },
                LeafContent::Edit(path) => {
                    let (cursor, top_line) = match view {
                        Some(PaneView::Edit { cursor, top_line }) => (Some(cursor), Some(top_line)),
                        _ => (None, None),
                    };
                    let binding = layout.pane(*id);
                    let in_place = binding.and_then(|p| p.edit_mode) == Some(EditMode::InPlace);
                    Pane::Edit {
                        path: path.clone(),
                        cursor,
                        top_line,
                        in_place,
                        theme: binding
                            .and_then(|b| b.theme)
                            .filter(|_| in_place)
                            .unwrap_or_default(),
                    }
                }
            };
            Some(Node::Pane(pane))
        }
        LayoutNode::Split {
            orientation,
            weights,
            children,
        } => Some(Node::Layout(Layout {
            orientation: saved_orientation(*orientation),
            weights: weights.clone(),
            children: children
                .iter()
                .map(|child| saved_node(child, layout, contents, views))
                .collect::<Option<_>>()?,
        })),
    }
}

/// The saved orientation of a published split: both place `Vertical` children side by side.
fn saved_orientation(orientation: SplitOrientation) -> PaneOrientation {
    match orientation {
        SplitOrientation::Horizontal => PaneOrientation::Horizontal,
        SplitOrientation::Vertical => PaneOrientation::Vertical,
    }
}

/// The saved reference to `pane`: the drawer when it is the bound `drawer`, its depth-first
/// index when it is a leaf of `tree`, and `None` otherwise.
fn pane_ref(tree: &LayoutNode, drawer: Option<PaneId>, pane: Option<PaneId>) -> Option<PaneRef> {
    let pane = pane?;
    if drawer == Some(pane) {
        return Some(PaneRef::Drawer);
    }
    leaf_index(tree, pane).map(PaneRef::Pane)
}

/// The depth-first index of leaf `id` under `tree`, or `None` when it is no leaf of it.
fn leaf_index(tree: &LayoutNode, id: PaneId) -> Option<usize> {
    fn walk(node: &LayoutNode, id: PaneId, index: &mut usize) -> Option<usize> {
        match node {
            LayoutNode::Leaf(leaf) => {
                let here = *index;
                *index += 1;
                (*leaf == id).then_some(here)
            }
            LayoutNode::Split { children, .. } => children.iter().find_map(|c| walk(c, id, index)),
        }
    }
    walk(tree, id, &mut 0)
}

/// The views a restored tab's leaves start with: `root`'s depth-first panes zipped with
/// `leaves`, the restored layout's leaves depth-first.
///
/// An edit pane with both a cursor and a top line seeds [`PaneView::Edit`], a preview with a
/// scroll seeds [`PaneView::Preview`], and nothing else seeds anything. Empty when `leaves` do
/// not number `root`'s panes, since a leaf Neovim could not make would shift every later view
/// onto the wrong pane. Seeding keeps a restored pane's saved view until its next capture.
#[must_use]
pub fn restored_views(root: &Node, leaves: &[PaneId]) -> HashMap<PaneId, PaneView> {
    let panes = root.panes();
    if panes.len() != leaves.len() {
        return HashMap::new();
    }
    panes
        .into_iter()
        .zip(leaves)
        .filter_map(|(pane, &id)| {
            let view = match pane {
                Pane::Edit {
                    cursor: Some(cursor),
                    top_line: Some(top_line),
                    ..
                } => PaneView::Edit {
                    cursor: *cursor,
                    top_line: *top_line,
                },
                Pane::Preview {
                    scroll: Some(scroll),
                    ..
                } => PaneView::Preview { scroll: *scroll },
                _ => return None,
            };
            Some((id, view))
        })
        .collect()
}

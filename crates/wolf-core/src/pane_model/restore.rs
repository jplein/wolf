//! Restoring a saved tab into the model (rule 9 of `specs/pane-model.md`): the phases, the
//! decode of the saved tree with its caps, the rebuild's answer, and the reopened drawer.

use crate::app_state::{self, Node, PaneOrientation, TabContent};
use crate::layout::SplitOrientation;
use crate::markdown::PreviewTheme;
use crate::pane_model::{
    restore_targets, EditMode, LayoutNode, PaneEffect, PaneId, PaneModel, PaneTree, RestorePhase,
    RestoreTarget, View, ZoomEvent, MAX_RESTORE_DEPTH, MAX_RESTORE_LEAVES,
};

/// Where a restore stands, with what each phase keeps.
#[derive(Clone, Debug)]
pub(crate) enum Restore {
    /// None was asked for.
    None,
    /// The saved tab, as `app_state::restored_tab` rewrote it, waits for the first pane, with
    /// [`saved_modes`] of the tab before that rewrite.
    Waiting {
        content: TabContent,
        modes: Vec<Option<EditMode>>,
    },
    /// The rebuild is in flight; `leaf_ids` are the decoded tree's leaves, depth-first.
    Rebuilding {
        content: TabContent,
        tree: PaneTree,
        leaf_ids: Vec<PaneId>,
        modes: Vec<Option<EditMode>>,
    },
    /// The reopened drawer has yet to bind; the focus's `FocusWin` went under `ticket`.
    AwaitingDrawer {
        zoom: Option<RestoreTarget>,
        focus: Option<RestoreTarget>,
        ticket: Option<u64>,
    },
    /// The restored zoom waits for Neovim to reach its leaf.
    AwaitingZoom(PaneId),
    Restored,
    Failed,
}

impl Restore {
    /// The published phase.
    pub(crate) fn phase(&self) -> RestorePhase {
        match self {
            Self::None => RestorePhase::None,
            Self::Waiting { .. } | Self::Rebuilding { .. } => RestorePhase::Waiting,
            Self::AwaitingDrawer { .. } => RestorePhase::AwaitingDrawer,
            Self::AwaitingZoom(_) => RestorePhase::AwaitingZoom,
            Self::Restored => RestorePhase::Restored,
            Self::Failed => RestorePhase::Failed,
        }
    }

    /// Whether a saved tab waits to be rebuilt, which holds back file opens and the restart's
    /// terminals.
    pub(crate) fn waits(&self) -> bool {
        matches!(self, Self::Waiting { .. } | Self::Rebuilding { .. })
    }

    /// Keeps the ticket of the focus's `FocusWin` while the drawer has yet to bind.
    pub(crate) fn keep_ticket(&mut self, sent: u64) {
        if let Self::AwaitingDrawer { ticket, .. } = self {
            *ticket = Some(sent);
        }
    }
}

/// The mode each pane of `content` was saved in, depth-first: an edit pane's by its
/// `in_place`, and `None` for a preview or a terminal pane. Read from the tab as saved, since
/// `app_state::restored_tab` turns a preview whose source is missing into an edit pane, which
/// takes the setting.
pub(super) fn saved_modes(content: &TabContent) -> Vec<Option<EditMode>> {
    let Some(root) = content.root.as_ref() else {
        return Vec::new();
    };
    root.panes()
        .into_iter()
        .map(|pane| match pane {
            app_state::Pane::Edit { in_place: true, .. } => Some(EditMode::InPlace),
            app_state::Pane::Edit { .. } => Some(EditMode::Plain),
            app_state::Pane::Preview { .. } | app_state::Pane::Terminal { .. } => None,
        })
        .collect()
}

/// The theme a restored leaf takes from its saved `pane`, read from the tab as
/// `app_state::restored_tab` rewrote it: a preview's, and that of an edit pane that edits in
/// place. `None` for any other pane, an edit pane restored empty included.
fn saved_theme(pane: &app_state::Pane) -> Option<PreviewTheme> {
    match pane {
        app_state::Pane::Preview { theme, .. }
        | app_state::Pane::Edit {
            in_place: true,
            theme,
            ..
        } => Some(*theme),
        app_state::Pane::Edit { .. } | app_state::Pane::Terminal { .. } => None,
    }
}

/// Whether `node` is a lone edit pane with no file, which rebuilds nothing.
fn is_empty_leaf(node: &Node) -> bool {
    matches!(node, Node::Pane(app_state::Pane::Edit { path, .. }) if path.is_empty())
}

/// The saved `node` as a tree whose leaves take fresh ids from `first`, with those ids
/// depth-first. `None` past [`MAX_RESTORE_LEAVES`] or [`MAX_RESTORE_DEPTH`], or for a tree
/// [`PaneTree::from_layout`] refuses.
fn decode(node: &Node, first: PaneId) -> Option<(PaneTree, Vec<PaneId>)> {
    if node.panes().len() > MAX_RESTORE_LEAVES || depth(node) > MAX_RESTORE_DEPTH {
        return None;
    }
    let mut next = first;
    let mut ids = Vec::new();
    let layout = to_layout(node, &mut next, &mut ids);
    Some((PaneTree::from_layout(&layout)?, ids))
}

/// The nesting of `node`, `1` for a pane. `serde_json`'s recursion limit bounds a stored tab
/// long before this recursion could matter.
fn depth(node: &Node) -> usize {
    match node {
        Node::Pane(_) => 1,
        Node::Layout(layout) => 1 + layout.children.iter().map(depth).max().unwrap_or(0),
    }
}

fn to_layout(node: &Node, next: &mut PaneId, ids: &mut Vec<PaneId>) -> LayoutNode {
    match node {
        Node::Pane(_) => {
            let id = *next;
            *next += 1;
            ids.push(id);
            LayoutNode::Leaf(id)
        }
        Node::Layout(layout) => LayoutNode::Split {
            orientation: match layout.orientation {
                PaneOrientation::Horizontal => SplitOrientation::Horizontal,
                PaneOrientation::Vertical => SplitOrientation::Vertical,
            },
            weights: layout.weights.clone(),
            children: layout
                .children
                .iter()
                .map(|child| to_layout(child, next, ids))
                .collect(),
        },
    }
}

impl PaneModel {
    /// Rule 9's step of a sync: with a saved tab waiting and exactly one pane bound, either
    /// applies the extras to that pane, a lone edit pane's saved mode and theme among them, or
    /// asks for the rebuild. Answers whether it asked, which ends the sync.
    pub(super) fn restore_step(&mut self, fx: &mut Vec<PaneEffect>) -> bool {
        if !matches!(self.restore, Restore::Waiting { .. }) || self.bound.is_empty() {
            return false;
        }
        let Restore::Waiting { content, modes } =
            std::mem::replace(&mut self.restore, Restore::Failed)
        else {
            return false;
        };
        if self.bound.len() > 1 {
            return false;
        }
        match content.root.as_ref() {
            Some(root) if !is_empty_leaf(root) => {
                let Some((tree, leaf_ids)) = decode(root, self.next_id) else {
                    return false;
                };
                let Some(spec) = app_state::tab_rebuild_spec(&content) else {
                    return false;
                };
                self.next_id += leaf_ids.len() as u64;
                self.restore = Restore::Rebuilding {
                    content,
                    tree,
                    leaf_ids,
                    modes,
                };
                fx.push(PaneEffect::Rebuild { spec });
                true
            }
            _ => {
                let leaves: Vec<Option<PaneId>> = self.leaves().into_iter().map(Some).collect();
                if let (Some(&Some(pane)), Some(&mode)) = (leaves.first(), modes.first()) {
                    self.give_saved_mode(pane, mode);
                }
                if let (Some(&Some(pane)), Some(Node::Pane(saved))) =
                    (leaves.first(), content.root.as_ref())
                {
                    self.give_saved_theme(pane, saved);
                }
                self.restore_extras(&content, &leaves, fx);
                false
            }
        }
    }

    /// The rebuild's answer: one handle per leaf, `0` for a leaf Neovim could not make, and
    /// `view` read after the call. No handle at all, or a count other than the leaf count,
    /// fails the restore and keeps the panes. Otherwise the decoded tree replaces the panes, a
    /// `0` leaf removed from it, each leaf saved as an edit pane is given its saved mode, each
    /// leaf whose saved pane holds a theme is given it, and the extras apply.
    pub(crate) fn rebuilt(&mut self, handles: &[i64], view: &View) -> Vec<PaneEffect> {
        let mut fx = Vec::new();
        let Restore::Rebuilding {
            content,
            mut tree,
            leaf_ids,
            modes,
        } = std::mem::replace(&mut self.restore, Restore::Failed)
        else {
            return fx;
        };
        if handles.is_empty() || handles.len() != leaf_ids.len() {
            return fx;
        }
        let mut kept = Vec::with_capacity(leaf_ids.len());
        for (&id, &win) in leaf_ids.iter().zip(handles) {
            if win == 0 {
                tree.remove(id);
                kept.push(None);
            } else {
                kept.push(Some(id));
            }
        }
        self.bound.clear();
        self.drawer.clear();
        self.zoomed = None;
        self.active = None;
        self.pending = super::PendingFocus::default();
        self.tree = Some(tree);
        for (&id, &win) in leaf_ids.iter().zip(handles) {
            if win != 0 {
                self.bind(id, win, view, view.reports);
            }
        }
        // `decode` walked this tree, so its panes are parallel to `leaf_ids`.
        let panes = content.root.as_ref().map(Node::panes).unwrap_or_default();
        for (&id, pane) in leaf_ids.iter().zip(panes) {
            self.give_saved_theme(id, pane);
        }
        for (&id, &mode) in leaf_ids.iter().zip(&modes) {
            self.give_saved_mode(id, mode);
        }
        self.restore_extras(&content, &kept, &mut fx);
        fx
    }

    /// Gives bound `pane` the mode a restore saved for it, `None` for none: at once when the pane
    /// has taken a mode, else for it to take when a report first shows it an edit pane, as a
    /// split's.
    fn give_saved_mode(&mut self, pane: PaneId, mode: Option<EditMode>) {
        let (Some(mode), Some(b)) = (mode, self.bound.get_mut(&pane)) else {
            return;
        };
        if b.mode.is_some() {
            b.mode = Some(mode);
        } else {
            b.inherit = Some(mode);
        }
    }

    /// Gives bound `pane` the theme its saved pane `saved` holds, by [`saved_theme`], in place of
    /// any it has taken; nothing when `saved` holds none.
    fn give_saved_theme(&mut self, pane: PaneId, saved: &app_state::Pane) {
        if let (Some(theme), Some(b)) = (saved_theme(saved), self.bound.get_mut(&pane)) {
            b.theme = Some(theme);
        }
    }

    /// The extras of a restore over `leaf_ids`, the restored leaves depth-first with `None` for
    /// one the rebuild dropped: the drawer's share, the focus, else the first leaf, active, and
    /// the zoom, at once or once the reopened drawer binds.
    fn restore_extras(
        &mut self,
        content: &TabContent,
        leaf_ids: &[Option<PaneId>],
        fx: &mut Vec<PaneEffect>,
    ) {
        if let Some(drawer) = content.drawer {
            if drawer.share.is_finite() && drawer.share > 0.0 && drawer.share < 1.0 {
                self.drawer_share = drawer.share;
            }
        }
        let drawer_open = content.drawer.is_some_and(|d| d.open);
        let targets = restore_targets(content.zoomed, content.focused, drawer_open, leaf_ids);
        let focus_leaf = match targets.focus {
            Some(RestoreTarget::Pane(id)) => Some(id),
            _ => None,
        };
        let first = leaf_ids.iter().flatten().next().copied();
        if let Some(active) = focus_leaf.or(first) {
            self.set_active(active);
        }
        if drawer_open {
            fx.push(PaneEffect::ReopenDrawer {
                focus_win: focus_leaf.and_then(|id| self.win_of(id)),
                label: content
                    .terminals
                    .as_ref()
                    .and_then(|terminals| terminals.drawer.clone()),
            });
            self.restore = Restore::AwaitingDrawer {
                zoom: targets.zoom,
                focus: targets.focus,
                ticket: None,
            };
            return;
        }
        if let Some(RestoreTarget::Pane(id)) = targets.zoom {
            self.apply_zoom(ZoomEvent::Restore(id));
        }
        self.restore = Restore::Restored;
    }

    /// The reopened drawer's answer: whether its toggle was queued, and the ticket of the focus's
    /// `FocusWin` that followed it. A drawer that could not start restores as one saved closed.
    pub(crate) fn restore_drawer(&mut self, started: bool, ticket: Option<u64>) {
        let Restore::AwaitingDrawer { zoom, .. } = self.restore else {
            return;
        };
        if started {
            if let Some(ticket) = ticket {
                self.restore.keep_ticket(ticket);
            }
            return;
        }
        if let Some(RestoreTarget::Pane(id)) = zoom {
            self.apply_zoom(ZoomEvent::Restore(id));
        }
        self.restore = Restore::Restored;
    }
}

#[cfg(test)]
mod tests {
    //! R8: the restored focus on a leaf holds while Neovim is still on the reopened drawer's
    //! window. A real Neovim shows this only when a sync falls between the drawer's report and
    //! the leaf's, which is timing, so the pure model is driven here with views built by hand.

    use std::collections::{HashMap, HashSet};

    use super::*;
    use crate::app_state::{Drawer, Layout, Pane, PaneRef};
    use crate::layout::LayoutIntent;
    use crate::render::WinBuffer;

    /// Neovim's startup window, which the rebuild keeps as leaf 0's.
    const LEAF0_WIN: i64 = 1000;
    /// The window the rebuild makes for leaf 1.
    const LEAF1_WIN: i64 = 1001;
    /// The reopened drawer's window.
    const DRAWER_WIN: i64 = 1002;
    /// The ticket core issued the leaf's watched `FocusWin`.
    const TICKET: u64 = 7;

    fn empty_edit() -> Node {
        Node::Pane(Pane::Edit {
            path: String::new(),
            cursor: None,
            top_line: None,
            in_place: false,
            theme: PreviewTheme::Traditional,
        })
    }

    /// Two empty edit leaves side by side, leaf 0 focused, the drawer saved open.
    fn saved_tab() -> TabContent {
        TabContent {
            root: Some(Node::Layout(Layout {
                orientation: PaneOrientation::Vertical,
                weights: vec![0.5, 0.5],
                children: vec![empty_edit(), empty_edit()],
            })),
            focused: Some(PaneRef::Pane(0)),
            drawer: Some(Drawer {
                open: true,
                share: 0.4,
            }),
            ..TabContent::default()
        }
    }

    /// A view of `windows`, `(win, grid)` each reported and shown, with Neovim on `active_win`
    /// after `reports` reports.
    fn view(active_win: i64, windows: &[(i64, u64)], reports: u64) -> View {
        View {
            active_win: Some(active_win),
            cursor_grid: windows
                .iter()
                .find(|(w, _)| *w == active_win)
                .map_or(1, |(_, g)| *g),
            windows: windows.to_vec(),
            grids: windows.iter().map(|(_, g)| *g).collect::<HashSet<u64>>(),
            reported: windows.iter().map(|(w, _)| *w).collect(),
            buffers: windows
                .iter()
                .map(|(w, _)| {
                    (
                        *w,
                        WinBuffer {
                            is_drawer: *w == DRAWER_WIN,
                            ..WinBuffer::default()
                        },
                    )
                })
                .collect::<HashMap<i64, WinBuffer>>(),
            reports,
            alive: true,
            ..View::default()
        }
    }

    #[test]
    fn a_restored_leaf_focus_holds_while_neovim_is_on_the_reopened_drawer() {
        let mut model = PaneModel::new(0);
        model.request_restore(&saved_tab());

        let fx = model.sync(&view(LEAF0_WIN, &[(LEAF0_WIN, 2)], 1), Vec::new());
        assert!(
            matches!(fx.as_slice(), [PaneEffect::Rebuild { .. }]),
            "premise: the first sync must bind the startup pane and ask for the rebuild; its \
             effects are {fx:?}"
        );

        let rebuilt = [(LEAF0_WIN, 2), (LEAF1_WIN, 3)];
        let fx = model.rebuilt(&[LEAF0_WIN, LEAF1_WIN], &view(LEAF0_WIN, &rebuilt, 2));
        assert!(
            matches!(
                fx.as_slice(),
                [PaneEffect::ReopenDrawer {
                    focus_win: Some(LEAF0_WIN),
                    label: None,
                }]
            ),
            "the rebuilt tab must reopen the drawer and then focus leaf 0's window {LEAF0_WIN} \
             with a watched FocusWin; its effects are {fx:?}"
        );
        let leaves = model.layout().leaves();
        model.restore_drawer(true, Some(TICKET));

        let with_drawer = [(LEAF0_WIN, 2), (LEAF1_WIN, 3), (DRAWER_WIN, 4)];
        let on_drawer = view(DRAWER_WIN, &with_drawer, 2);
        model.sync(
            &on_drawer,
            vec![(2, LayoutIntent::DrawerOpen { win: DRAWER_WIN })],
        );
        let layout = model.layout();
        assert!(
            layout.drawer.is_some()
                && layout.restore == RestorePhase::Restored
                && layout.active == Some(leaves[0]),
            "the step that binds the reopened drawer, with Neovim still on it, must read the \
             drawer bound, Restored and leaf {} active; the layout is {layout:?}. The drawer \
             active means the restored focus was not held",
            leaves[0]
        );

        model.sync(&on_drawer, Vec::new());
        let active = model.layout().active;
        assert_eq!(
            active,
            Some(leaves[0]),
            "a second step with Neovim still on the drawer's window must keep leaf {} active, \
             not {active:?}",
            leaves[0]
        );

        model.sync(&view(LEAF0_WIN, &with_drawer, 3), Vec::new());
        let (active, pending) = (model.layout().active, model.pending.pane());
        assert_eq!(
            (active, pending),
            (Some(leaves[0]), None),
            "once Neovim reports leaf 0's window, leaf {} must be active with nothing pending",
            leaves[0]
        );
    }
}

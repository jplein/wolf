//! [`WolfCore`]'s saved tab: it captures its tab by `crate::saved_tab`'s rules and posts it to
//! the [`AppStateStore`] its front-end attached, under its [`TabId`].
//!
//! `specs/application-state.md` §4 is the contract. A capture reads the published layout and the
//! snapshot and makes no RPC; a view capture, at §4's moments, reads an edit pane's cursor from
//! the snapshot with [`WolfCore::window_cursor`], and nothing waits on Neovim.

use std::collections::{HashMap, HashSet};

use crate::api::WolfCore;
use crate::app_state::{Node, Sidebar, Tab, TabTerminals, TerminalLabel};
use crate::app_state_store::AppStateStore;
use crate::ids::TabId;
use crate::liveness::Liveness;
use crate::pane_model::{PaneId, PaneLayout, RestorePhase};
use crate::saved_tab::{captured_tab, may_capture, restored_views, LeafContent, PaneView};

/// What a core holds of its saved tab.
pub(crate) struct SavedTabState {
    /// The ID its tab carries.
    id: TabId,
    /// The store the tab is posted to, and the ID it is posted under.
    store: Option<(AppStateStore, TabId)>,
    /// The tab as saved, which the core writes until it captures its own.
    seed: Option<Tab>,
    /// Whether the tab has a folder; without one a capture writes an empty tab.
    has_folder: bool,
    /// The sidebar the front-end last handed core.
    sidebar: Sidebar,
    /// The last capture.
    captured: Option<Tab>,
    /// The tab last posted, or that would have been with no store attached.
    posted: Option<Tab>,
    /// Each tree leaf's last captured view.
    views: HashMap<PaneId, PaneView>,
    /// The tree leaves whose view a front-end holds, which a capture keeps.
    held: HashSet<PaneId>,
    /// The scroll each preview window last reported, keyed by window.
    scrolls: HashMap<i64, f64>,
    /// The restart generation `views` and `scrolls` belong to.
    generation: u64,
    /// The root of the tab a restore rebuilds, kept until its views are seeded.
    restored_root: Option<Node>,
}

impl Default for SavedTabState {
    fn default() -> Self {
        Self {
            id: TabId::random(),
            store: None,
            seed: None,
            has_folder: true,
            sidebar: Sidebar::default(),
            captured: None,
            posted: None,
            views: HashMap::new(),
            held: HashSet::new(),
            scrolls: HashMap::new(),
            generation: 0,
            restored_root: None,
        }
    }
}

impl WolfCore {
    /// Posts this core's tab to `store` under `id` from now on, and posts what it holds at once.
    /// The tab carries `id` from then on, the seed's included.
    ///
    /// The tab posted is the last capture, else the tab handed to [`seed_tab`](Self::seed_tab),
    /// each with the sidebar of [`set_sidebar`](Self::set_sidebar); with neither, nothing is
    /// posted. A capture runs on each [`sync_panes`](Self::sync_panes), pane operation and
    /// placed file, and on each change handed to core, while
    /// [`saved_tab::may_capture`](crate::saved_tab::may_capture) holds.
    pub fn save_tab_to(&self, store: AppStateStore, id: TabId) {
        {
            let mut saved = self.saved.borrow_mut();
            saved.id = id;
            saved.posted = None;
            saved.store = Some((store, id));
        }
        self.save_tab();
    }

    /// Has the tab carry `id` from now on, as [`save_tab_to`](Self::save_tab_to) does, with no
    /// store attached: a session client posts the tab to its own.
    pub(crate) fn save_tab_as(&self, id: TabId) {
        {
            let mut saved = self.saved.borrow_mut();
            saved.id = id;
            saved.posted = None;
            saved.store = None;
        }
        self.save_tab();
    }

    /// Takes `tab` as the tab this core was restored from, which it writes until it captures
    /// its own. It is the saved tab as read, never as `app_state::restored_tab` rewrites it, so
    /// a launch that finds a file missing does not write the loss back. The seed's ID is replaced
    /// by the core's.
    pub fn seed_tab(&self, tab: Tab) {
        {
            let mut saved = self.saved.borrow_mut();
            saved.seed = Some(tab);
            saved.captured = None;
        }
        self.save_tab();
    }

    /// Whether the tab has a folder: `true` until a call says otherwise. Without one, a capture
    /// writes an empty tab, so a front-end sets it before the tab's first wake, or the empty
    /// tab's Neovim's directory is written as a folder, with its project state.
    pub fn set_has_folder(&self, has_folder: bool) {
        {
            let mut saved = self.saved.borrow_mut();
            if saved.has_folder == has_folder {
                return;
            }
            saved.has_folder = has_folder;
        }
        self.save_tab();
    }

    /// The tab's sidebar, which the front-end owns and core writes as handed:
    /// `Sidebar::default()` until the first call.
    pub fn set_sidebar(&self, sidebar: Sidebar) {
        {
            let mut saved = self.saved.borrow_mut();
            if saved.sidebar == sidebar {
                return;
            }
            saved.sidebar = sidebar;
        }
        self.save_tab();
    }

    /// Records the scroll preview window `win` reports, the fraction of its page above the
    /// viewport, which the next capture of its pane takes, and which the pane's history entry for
    /// the preview takes when the pane leaves it ([`crate::nav_history`]). A value that is not
    /// finite is ignored. A front-end reports none while a restored scroll waits to apply.
    pub fn set_preview_scroll(&self, win: i64, scroll: f64) {
        if !scroll.is_finite() {
            return;
        }
        self.forget_stale_views();
        self.saved.borrow_mut().scrolls.insert(win, scroll);
        // Its own statement, so the snapshot guard drops before the nav mutex is taken.
        let source = self
            .snapshot
            .read()
            .previews
            .get(&win)
            .map(|p| p.source_path.clone());
        if let Some(source) = source {
            self.nav_history.lock().note_scroll(win, &source, scroll);
        }
    }

    /// Captures the view of every pane of the tab's tree, then saves: §4's moments a front-end
    /// owns, a tab switched away from, a window closing and quit. An edit pane's cursor is read
    /// from the snapshot while Neovim is `Alive`, through [`window_cursor`](Self::window_cursor),
    /// so nothing waits on Neovim.
    pub fn capture_views(&self) {
        let layout = self.pane_layout.borrow().clone();
        for pane in layout.leaves() {
            self.capture_view(&layout, pane);
        }
        self.save_tab();
    }

    /// Holds tree leaf `pane`'s view while `held`: a capture keeps the leaf's last view, the one
    /// a restore seeds, and reads nothing from Neovim. Saves nothing.
    ///
    /// A front-end holds a restored edit pane's view until it applies it again with
    /// [`set_window_cursor`](Self::set_window_cursor), since Neovim re-scrolls a window whose
    /// grid is resized. A restart forgets every hold.
    pub fn hold_view(&self, pane: PaneId, held: bool) {
        self.forget_stale_views();
        let mut saved = self.saved.borrow_mut();
        if held {
            saved.held.insert(pane);
        } else {
            saved.held.remove(&pane);
        }
    }

    /// The tab this core last posted, or would have posted with no store attached. It carries the
    /// core's ID, a random one until [`save_tab_to`](Self::save_tab_to).
    #[must_use]
    pub fn saved_tab(&self) -> Option<Tab> {
        self.saved.borrow().posted.clone()
    }

    /// Keeps the root of the tab a restore rebuilds, whose views seed the restored leaves once
    /// the rebuild is done.
    pub(super) fn note_restored_root(&self, root: Option<Node>) {
        self.saved.borrow_mut().restored_root = root;
    }

    /// Captures the view of `before`, the active pane read before a step, when the step moved
    /// the focus off it and it is still a leaf of the tree.
    pub(super) fn capture_left(&self, before: Option<PaneId>) {
        let layout = self.pane_layout.borrow().clone();
        let Some(left) = before.filter(|&left| layout.active != Some(left)) else {
            return;
        };
        if layout.leaves().contains(&left) {
            self.capture_view(&layout, left);
        }
    }

    /// Captures tree leaf `pane`'s view: an edit pane's cursor and top line, read from the
    /// snapshot while Neovim is `Alive`, or a preview's last reported scroll. A terminal pane has no view, and
    /// a read that answers nothing keeps the last view. A pane [held](Self::hold_view) keeps its
    /// last view, and nothing is read.
    fn capture_view(&self, layout: &PaneLayout, pane: PaneId) {
        let Some(win) = layout.pane(pane).map(|binding| binding.win) else {
            return;
        };
        self.forget_stale_views();
        if self.saved.borrow().held.contains(&pane) {
            return;
        }
        let (preview, terminal) = {
            let snap = self.snapshot.read();
            let terminal = snap
                .win_buffers
                .get(&win)
                .is_some_and(|buffer| buffer.terminal.is_some());
            (snap.previews.contains_key(&win), terminal)
        };
        if terminal {
            return;
        }
        if preview {
            let mut saved = self.saved.borrow_mut();
            if let Some(&scroll) = saved.scrolls.get(&win) {
                saved.views.insert(pane, PaneView::Preview { scroll });
            }
            return;
        }
        if self.liveness() != Liveness::Alive {
            return;
        }
        if let Some(read) = self.window_cursor(win) {
            self.saved.borrow_mut().views.insert(
                pane,
                PaneView::Edit {
                    cursor: read.cursor,
                    top_line: read.top_line,
                },
            );
        }
    }

    /// Forgets the views, scrolls and holds of a Neovim a restart replaced.
    fn forget_stale_views(&self) {
        let generation = self.restart_generation();
        let mut saved = self.saved.borrow_mut();
        if saved.generation != generation {
            saved.generation = generation;
            saved.views.clear();
            saved.scrolls.clear();
            saved.held.clear();
        }
    }

    /// Captures the tab while [`may_capture`] holds, then posts the last capture, else the seed,
    /// with the current sidebar, when that differs from what was posted. Seeds the views of a
    /// restored tab first, once its rebuild is done. Makes no RPC.
    pub(super) fn save_tab(&self) {
        self.forget_stale_views();
        let layout = self.pane_layout.borrow().clone();
        let alive = self.liveness() == Liveness::Alive;
        let (capture, has_folder) = {
            let mut saved = self.saved.borrow_mut();
            if layout.restore != RestorePhase::Waiting {
                if let Some(root) = saved.restored_root.take() {
                    if layout.restore != RestorePhase::Failed {
                        saved.views = restored_views(&root, &layout.leaves());
                    }
                }
            }
            if layout.root.is_some() {
                saved.views.retain(|id, _| layout.pane(*id).is_some());
                saved.held.retain(|id| layout.pane(*id).is_some());
            }
            let capture = may_capture(alive, layout.restore, saved.has_folder, saved.seed.as_ref());
            (capture, saved.has_folder)
        };
        if capture {
            let contents = self.leaf_contents(&layout);
            let directory = if has_folder {
                self.tab_directory()
            } else {
                String::new()
            };
            let started = self.terminals.started();
            let drawer = self.drawer_label(&layout);
            let mut saved = self.saved.borrow_mut();
            let sidebar = saved.sidebar.clone();
            let id = saved.id;
            if let Some(mut tab) =
                captured_tab(id, directory, sidebar, &layout, &contents, &saved.views)
            {
                if tab.content.root.is_some() && started > 0 {
                    tab.content.terminals = Some(TabTerminals { started, drawer });
                }
                saved.captured = Some(tab);
            }
        }
        self.post_tab();
    }

    /// Posts the last capture, else the seed, with the current sidebar, when it differs from
    /// what was posted.
    fn post_tab(&self) {
        let mut saved = self.saved.borrow_mut();
        let Some(mut tab) = saved.captured.clone().or_else(|| saved.seed.clone()) else {
            return;
        };
        tab.id = saved.id;
        tab.content.sidebar = saved.sidebar.clone();
        if saved.posted.as_ref() == Some(&tab) {
            return;
        }
        if let Some((store, id)) = &saved.store {
            store.set_tab(*id, tab.clone());
        }
        saved.posted = Some(tab);
    }

    /// What each tree leaf's window holds, from the snapshot's window maps; a leaf whose window
    /// is in neither map has no entry, which refuses the capture.
    fn leaf_contents(&self, layout: &PaneLayout) -> HashMap<PaneId, LeafContent> {
        // A terminal leaf's session, so its directory is read once the guard drops.
        let mut sessions = Vec::new();
        let mut contents = HashMap::new();
        {
            let snap = self.snapshot.read();
            for id in layout.leaves() {
                let Some(win) = layout.pane(id).map(|binding| binding.win) else {
                    continue;
                };
                if let Some(preview) = snap.previews.get(&win) {
                    let source = preview.source_path.to_string_lossy().into_owned();
                    contents.insert(id, LeafContent::Preview(source));
                } else if let Some(buffer) = snap.win_buffers.get(&win) {
                    match buffer.terminal {
                        Some(session) => sessions.push((id, session)),
                        None => {
                            let path = buffer
                                .path
                                .as_ref()
                                .map(|path| path.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            contents.insert(id, LeafContent::Edit(path));
                        }
                    }
                }
            }
        }
        for (id, session) in sessions {
            let directory = self
                .terminal_cwd(session)
                .map(|cwd| cwd.to_string_lossy().into_owned())
                .unwrap_or_default();
            let label = self.terminals.label(session);
            contents.insert(
                id,
                LeafContent::Terminal {
                    path: directory,
                    number: label.as_ref().map(|label| label.number),
                    name: label.and_then(|label| label.name),
                },
            );
        }
        contents
    }

    /// The number and name of the terminal the open drawer's pane shows, by the snapshot; `None`
    /// while the drawer is closed or shows no terminal.
    fn drawer_label(&self, layout: &PaneLayout) -> Option<TerminalLabel> {
        let win = layout.pane(layout.drawer?)?.win;
        let session = self.snapshot.read().win_buffers.get(&win)?.terminal?;
        self.terminals.label(session)
    }

    /// A folder tab's directory: Neovim's live working directory, else the configured one,
    /// canonicalized where it can be, so a tab saved before Neovim reports keeps its folder.
    fn tab_directory(&self) -> String {
        self.live_cwd()
            .unwrap_or_else(|| {
                std::fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone())
            })
            .to_string_lossy()
            .into_owned()
    }
}

impl SavedTabState {
    /// Forgets the tab in the attached store, as its core goes.
    pub(crate) fn forget(self) {
        if let Some((store, id)) = self.store {
            store.forget_tab(id);
        }
    }
}

//! The pane model: each tab's tree of editor panes, every pane's binding to a Neovim window, its
//! grid, its terminal and its preview theme, each edit pane's mode, the active pane, the zoom, the
//! terminal drawer and its share, the restore of a saved tab, the rebinding after a Neovim
//! restart, the other-pane and file-open targets, and a pane drag's drop target.
//!
//! `specs/pane-model.md` is the contract. The model is pure: no IO, no RPC and no lock.
//! [`WolfCore::sync_panes`](crate::WolfCore::sync_panes) hands it one owned [`View`] of core per
//! step and carries out the [`PaneEffect`]s it returns, feeding the answers of the rebuild and
//! the whole-tab split back in; the model's state is published as a [`PaneLayout`]. The
//! edit-in-place setting reaches it as a closure its caller hands [`PaneModel::settle_modes`],
//! which calls it only when a pane takes the setting.

mod drag;
mod focus;
mod restore;
mod targets;
mod tree;
mod zoom;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::path::PathBuf;

use crate::app_state::{self, Node, Pane, PaneOrientation, PaneRef, TabContent, TerminalLabel};
use crate::file_open::{choose_pane, PanePlacement};
use crate::input::InputEvent;
use crate::layout::{LayoutIntent, SplitOrientation};
use crate::markdown::PreviewTheme;
use crate::open_channel::OpenWait;
use crate::render::WinBuffer;
use crate::terminal::TerminalId;

pub use drag::{drop_target, may_drag_pane, DropTarget, DROP_ZONE_SHARE};
pub use focus::{
    bottom_most_leaf, drawer_up_target, focus_target, pick_initial_window, DrawerState, FocusHold,
    PendingFocus,
};
pub use targets::{
    other_pane_target, terminal_restore, OtherPaneTarget, OtherSide, TerminalRestore,
};
pub use tree::{PaneEdge, PaneRect, PaneTree};
pub use zoom::{
    focus_origin, restore_targets, zoomed_after, zoomed_other_pane_target, RestoreTarget,
    RestoreTargets, ZoomEvent,
};

use focus::initial_window;
use restore::Restore;
use tree::clamp_to_smallest;

/// Names a pane: allocated from 1 per core, never reused, and not reset by a Neovim restart.
pub type PaneId = u64;

/// The fewest columns a resize leaves either side of the dragged divider.
pub const MIN_PANE_COLS: u16 = 10;

/// The fewest rows a resize leaves either side of the dragged divider, the drawer's included.
pub const MIN_PANE_ROWS: u16 = 3;

/// The drawer's share of the pane area until a resize or a restore sets it: `init.lua` opens the
/// drawer at a third of the rows.
pub const DRAWER_SHARE: f64 = 1.0 / 3.0;

/// The most leaves a saved tab may have for its restore to rebuild it.
pub const MAX_RESTORE_LEAVES: usize = 64;

/// The deepest nesting a saved tab may have for its restore to rebuild it.
pub const MAX_RESTORE_DEPTH: usize = 32;

/// The arithmetic floor on the drawer's share and its complement, as on a pair fraction.
const MIN_SHARE: f64 = 1e-6;

/// What core publishes of a tab's panes, read after a wake once
/// [`WolfCore::sync_panes`](crate::WolfCore::sync_panes) has advanced the model.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PaneLayout {
    /// `0` before anything is published, then one more per published change.
    pub version: u64,
    /// The tree of editor panes; `None` until the first pane binds, and while every tree pane
    /// has closed.
    pub root: Option<LayoutNode>,
    /// The drawer's pane, outside the tree, while it is open.
    pub drawer: Option<PaneId>,
    /// The drawer's share of the pane area's height.
    pub drawer_share: f64,
    /// Every bound pane: the tree's leaves depth-first, then the drawer.
    pub panes: Vec<PaneBinding>,
    /// The pane keys go to.
    pub active: Option<PaneId>,
    /// The zoomed pane, shown alone over the pane area.
    pub zoomed: Option<PaneId>,
    /// Where the restore of a saved tab stands.
    pub restore: RestorePhase,
    /// The default theme as the model last read or set it, which a pane with no theme takes
    /// when it first shows a page; `None` until the model has read it.
    pub default_theme: Option<PreviewTheme>,
}

impl Default for PaneLayout {
    fn default() -> Self {
        Self {
            version: 0,
            root: None,
            drawer: None,
            drawer_share: DRAWER_SHARE,
            panes: Vec::new(),
            active: None,
            zoomed: None,
            restore: RestorePhase::None,
            default_theme: None,
        }
    }
}

impl PaneLayout {
    /// The tree's leaves, depth-first; empty with no tree.
    #[must_use]
    pub fn leaves(&self) -> Vec<PaneId> {
        fn walk(node: &LayoutNode, out: &mut Vec<PaneId>) {
            match node {
                LayoutNode::Leaf(id) => out.push(*id),
                LayoutNode::Split { children, .. } => {
                    for child in children {
                        walk(child, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            walk(root, &mut out);
        }
        out
    }

    /// Pane `id`'s binding, or `None` for a pane the layout does not hold.
    #[must_use]
    pub fn pane(&self, id: PaneId) -> Option<&PaneBinding> {
        self.panes.iter().find(|p| p.id == id)
    }

    /// Every theme a preview pane may take, Traditional first, for a front-end's picker, each
    /// with its [`PreviewTheme::title`].
    #[must_use]
    pub fn themes(&self) -> &'static [PreviewTheme] {
        &PreviewTheme::ALL
    }

    /// The pane bound to window `win`, or `None`.
    #[must_use]
    pub fn pane_for_win(&self, win: i64) -> Option<PaneId> {
        self.panes.iter().find(|p| p.win == win).map(|p| p.id)
    }

    /// The terminal sessions the pane area shows: every pane's, or the zoomed pane's alone while
    /// the zoomed pane is bound.
    #[must_use]
    pub fn shown_terminals(&self) -> BTreeSet<TerminalId> {
        match self.zoomed.and_then(|z| self.pane(z)) {
            Some(zoomed) => zoomed.terminal.into_iter().collect(),
            None => self.panes.iter().filter_map(|p| p.terminal).collect(),
        }
    }

    /// Applies a `Resize` or `ResizeDrawer` as [`PaneModel::op`] would over the pane area `area`,
    /// `(cols, rows)`, the version untouched. Answers whether it applied: `false`, with nothing
    /// changed, for any other operation or one that does not apply.
    pub(crate) fn apply_resize(&mut self, op: &PaneOp, area: (u16, u16)) -> bool {
        match op {
            PaneOp::Resize {
                path,
                boundary,
                fraction,
            } => {
                let Some(mut tree) = self.root.as_ref().and_then(PaneTree::from_layout) else {
                    return false;
                };
                if !tree.resize(path, *boundary, *fraction, area) {
                    return false;
                }
                self.root = Some(tree.layout());
                true
            }
            PaneOp::ResizeDrawer(share) => match drawer_share(*share, area.1) {
                Some(share) => {
                    self.drawer_share = share;
                    true
                }
                None => false,
            },
            _ => false,
        }
    }
}

/// The drawer's share `share` gives over a pane area `rows` tall, its editor side kept at least
/// [`MIN_PANE_ROWS`] rows; `None` for a share that is not finite.
fn drawer_share(share: f64, rows: u16) -> Option<f64> {
    if !share.is_finite() {
        return None;
    }
    let editor = clamp_to_smallest(1.0 - share, f64::from(rows), MIN_PANE_ROWS)
        .clamp(MIN_SHARE, 1.0 - MIN_SHARE);
    Some(1.0 - editor)
}

/// A node of the published tree.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum LayoutNode {
    /// A pane.
    Leaf(PaneId),
    /// Children laid out along `orientation`, each taking its weight's share of the split.
    Split {
        /// `Vertical` places the children side by side, `Horizontal` stacks them.
        orientation: SplitOrientation,
        /// One weight per child, summing to 1 but where a saved tab's did not.
        weights: Vec<f64>,
        /// The children, left to right or top to bottom.
        children: Vec<LayoutNode>,
    },
}

/// A pane's binding to Neovim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PaneBinding {
    /// The pane.
    pub id: PaneId,
    /// Its Neovim window.
    pub win: i64,
    /// The window's grid, once a flush has reported it.
    pub grid: Option<u64>,
    /// The terminal session the window shows, for a terminal pane.
    pub terminal: Option<TerminalId>,
    /// The pane's preview theme: `None` until it first shows a page, a preview or an
    /// edit-in-place page, or a restore gives it one, then the theme it keeps while it exists,
    /// whatever it shows.
    pub theme: Option<PreviewTheme>,
    /// The edit pane's mode; `None` for a preview pane, a terminal pane, the drawer, and a pane
    /// whose window no report has named.
    pub edit_mode: Option<EditMode>,
}

/// An edit pane's mode, which it takes when it becomes an edit pane and keeps while it is one
/// (`specs/pane-model.md#edit-in-place`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EditMode {
    /// The pane edits in place.
    InPlace,
    /// The pane shows the plain character grid.
    Plain,
}

impl EditMode {
    /// The mode the edit-in-place setting gives a pane: in place when `on`.
    #[must_use]
    pub fn from_setting(on: bool) -> Self {
        if on {
            Self::InPlace
        } else {
            Self::Plain
        }
    }

    /// The other mode.
    #[must_use]
    pub fn flipped(self) -> Self {
        match self {
            Self::InPlace => Self::Plain,
            Self::Plain => Self::InPlace,
        }
    }
}

/// What Toggle Edit in Place did, as
/// [`WolfCore::toggle_edit_in_place`](crate::WolfCore::toggle_edit_in_place) answers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EditInPlaceToggle {
    /// Whether it flipped the active edit pane's mode.
    pub pane_changed: bool,
    /// The edit-in-place setting after it.
    pub setting: bool,
}

/// The toast of a Toggle Edit in Place that changed no pane and turned the setting on.
pub const EDIT_IN_PLACE_ON_TOAST: &str = "Edit in place is on for new edit panes";

/// The toast of a Toggle Edit in Place that changed no pane and turned the setting off.
pub const EDIT_IN_PLACE_OFF_TOAST: &str = "Edit in place is off for new edit panes";

impl EditInPlaceToggle {
    /// The toast that says what the setting became, [`EDIT_IN_PLACE_ON_TOAST`] or
    /// [`EDIT_IN_PLACE_OFF_TOAST`], when the toggle changed no pane and so nothing on screen;
    /// `None` when it flipped the active edit pane.
    #[must_use]
    pub fn toast(self) -> Option<&'static str> {
        if self.pane_changed {
            None
        } else if self.setting {
            Some(EDIT_IN_PLACE_ON_TOAST)
        } else {
            Some(EDIT_IN_PLACE_OFF_TOAST)
        }
    }
}

/// Where the restore of a saved tab stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RestorePhase {
    /// No restore was asked for.
    #[default]
    None,
    /// The saved tab waits for the first pane, or for its rebuild.
    Waiting,
    /// The tree is rebuilt, and the reopened drawer has yet to bind.
    AwaitingDrawer,
    /// The restored zoom waits for Neovim to reach its pane.
    AwaitingZoom,
    /// The restore is done.
    Restored,
    /// The restore could not run; the panes are as they were.
    Failed,
}

/// A layout operation, for [`WolfCore::pane_op`](crate::WolfCore::pane_op).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PaneOp {
    /// Split the active pane; Neovim decides, and the new pane arrives as a split.
    Split(SplitOrientation),
    /// Close the active pane; Neovim decides, and the close arrives as the window going.
    Close,
    /// Move the divider between children `boundary` and `boundary + 1` of the split at `path`,
    /// the child indices from the root, so child `boundary` takes `fraction` of the pair.
    Resize {
        /// The split's child indices from the root.
        path: Vec<usize>,
        /// The divider's index.
        boundary: usize,
        /// The left or top child's share of the pair.
        fraction: f64,
    },
    /// Set the drawer's share of the pane area's height.
    ResizeDrawer(f64),
    /// Move tree pane `pane` to `edge` of tree pane `target`, the tree becoming what
    /// [`PaneTree::moved`] gives; refused while a pane is zoomed, and where `moved` refuses it.
    Move {
        /// The pane moved.
        pane: PaneId,
        /// The pane split to take it.
        target: PaneId,
        /// The edge of `target` that `pane` goes to.
        edge: PaneEdge,
    },
    /// Make this pane active, unzooming when the zoom hides it, and move Neovim to its window.
    Focus(PaneId),
    /// Zoom the active pane, or unzoom.
    ToggleZoom,
    /// Open, focus or hide the drawer, as `WolfCore::toggle_terminal` does.
    ToggleDrawer,
    /// Set the theme of pane `pane`, which shows a preview or an edit-in-place page, and make it
    /// the default; nothing for a pane that shows neither.
    SetTheme {
        /// The pane.
        pane: PaneId,
        /// Its new theme.
        theme: PreviewTheme,
    },
    /// The pane area's size in cells, which a resize keeps the smallest pane in.
    SetArea {
        /// Columns.
        cols: u16,
        /// Rows.
        rows: u16,
    },
}

/// What one step of the model reads of core, owned, so no lock is held while the model runs.
#[derive(Clone, Debug, Default)]
pub(crate) struct View {
    /// Neovim's current window.
    pub(crate) active_win: Option<i64>,
    /// The grid the cursor is on.
    pub(crate) cursor_grid: u64,
    /// Each window with a grid, as `(win, grid)`.
    pub(crate) windows: Vec<(i64, u64)>,
    /// Every grid the snapshot holds.
    pub(crate) grids: HashSet<u64>,
    /// Every window the last `wolf_windows` report listed.
    pub(crate) reported: HashSet<i64>,
    /// The buffer each reported window shows, but a preview's.
    pub(crate) buffers: HashMap<i64, WinBuffer>,
    /// The source of each preview window.
    pub(crate) previews: HashMap<i64, PathBuf>,
    /// Every window with an entry in `Snapshot.in_place`, which shows an edit-in-place page.
    pub(crate) in_place: HashSet<i64>,
    /// The `wolf_windows` reports applied, read before the snapshot.
    pub(crate) reports: u64,
    /// The restart generation.
    pub(crate) generation: u64,
    /// Whether Neovim is `Alive`.
    pub(crate) alive: bool,
    /// The terminal sessions still running.
    pub(crate) live_terminals: Vec<TerminalId>,
    /// The watched `FocusWin` ticket Neovim refused, if any.
    pub(crate) refused: Option<u64>,
}

impl View {
    /// The grid of window `win`, once a flush has reported it.
    fn grid_for_win(&self, win: i64) -> Option<u64> {
        self.windows
            .iter()
            .find(|(w, _)| *w == win)
            .map(|(_, grid)| *grid)
    }

    /// The session window `win` shows, by its last report.
    fn terminal(&self, win: i64) -> Option<TerminalId> {
        self.buffers.get(&win).and_then(|b| b.terminal)
    }

    /// Whether window `win` shows a page: a preview, or an edit-in-place page.
    fn shows_page(&self, win: i64) -> bool {
        self.previews.contains_key(&win) || self.in_place.contains(&win)
    }

    /// What window `win` shows, by the last reports; `None` while none names it.
    fn shows(&self, win: i64) -> Option<Shows> {
        if self.previews.contains_key(&win) {
            return Some(Shows::Preview);
        }
        let buffer = self.buffers.get(&win)?;
        Some(match buffer.terminal {
            Some(_) => Shows::Terminal,
            None => Shows::Edit,
        })
    }
}

/// What a pane's window shows, which decides whether the pane is an edit pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    /// A buffer that is neither a preview nor a terminal: the pane is an edit pane.
    Edit,
    /// A preview scratch.
    Preview,
    /// A terminal session.
    Terminal,
}

/// A `wolf --wait` handed to the tab with a placed file.
pub(crate) struct Waiter(pub(crate) OpenWait);

impl fmt::Debug for Waiter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Waiter")
    }
}

/// What the model asks core to do, in order.
#[derive(Debug)]
pub(crate) enum PaneEffect {
    /// Queue a `FocusWin` of `win`; a watched one is the pending focus request's, and its ticket
    /// goes back through [`PaneModel::watch_sent`].
    FocusWin {
        /// The window.
        win: i64,
        /// Whether its refusal is watched.
        watched: bool,
    },
    /// Queue an input event.
    Input(InputEvent),
    /// `WolfCore::toggle_terminal`.
    ToggleTerminal,
    /// Queue a bind of a running session into a new vertical split.
    BindTerminal(TerminalId),
    /// Hand a `wolf --wait` to the buffer showing `path`.
    Wait {
        /// The file.
        path: PathBuf,
        /// The wait.
        wait: Waiter,
    },
    /// The restore's blocking rebuild; the handles go back through [`PaneModel::rebuilt`].
    Rebuild {
        /// The rebuild document.
        spec: String,
    },
    /// The restore's drawer toggle, then a watched `FocusWin` of `focus_win` when it starts; the
    /// answer goes back through [`PaneModel::restore_drawer`].
    ReopenDrawer {
        /// The focused leaf's window.
        focus_win: Option<i64>,
        /// The number and name the drawer's terminal was saved with.
        label: Option<TerminalLabel>,
    },
    /// The whole-tab split's blocking call; its window goes back through
    /// [`PaneModel::split_left_done`].
    SplitLeft {
        /// The file.
        path: PathBuf,
    },
    /// Read the stored default theme; it goes back, with a view read after it, through
    /// [`PaneModel::theme_new_pages`].
    ReadDefaultTheme,
    /// Store this theme as the default.
    WriteDefaultTheme(PreviewTheme),
    /// `WolfCore::preview_file` of `path` in the preview window `win`, then `fallback`, the
    /// plain open, when it answers `0`.
    Preview {
        /// The preview pane's window.
        win: i64,
        /// The file.
        path: PathBuf,
        /// The open queued when the file is not previewed.
        fallback: InputEvent,
    },
}

/// A bound pane.
#[derive(Clone, Copy, Debug)]
struct Bound {
    win: i64,
    grid: Option<u64>,
    terminal: Option<TerminalId>,
    theme: Option<PreviewTheme>,
    /// The reports applied before the pane's window was known to exist.
    stamp: u64,
    /// The edit pane's mode; `None` while the pane is no edit pane.
    mode: Option<EditMode>,
    /// The mode a split takes from the pane it split, or a restored edit leaf its saved one,
    /// until a report first names its window.
    inherit: Option<EditMode>,
}

impl Bound {
    /// Drops the mode, and the one a split would take, as the pane is found no edit pane.
    fn forget_mode(&mut self) {
        self.mode = None;
        self.inherit = None;
    }
}

/// A file waiting to be placed.
#[derive(Debug)]
pub(crate) struct FileOpen {
    pub(crate) path: PathBuf,
    pub(crate) at: Option<(u64, u64)>,
    pub(crate) wait: Option<Waiter>,
}

/// The terminals a restart left to put back.
#[derive(Clone, Debug)]
struct RestartNote {
    splits: Vec<TerminalId>,
    drawer: bool,
}

/// The model's state. See the module doc.
#[derive(Debug)]
pub(crate) struct PaneModel {
    tree: Option<PaneTree>,
    bound: BTreeMap<PaneId, Bound>,
    next_id: PaneId,
    active: Option<PaneId>,
    zoomed: Option<PaneId>,
    drawer: DrawerState,
    drawer_share: f64,
    area: (u16, u16),
    pending: PendingFocus,
    restore: Restore,
    generation: u64,
    restart: Option<RestartNote>,
    intents: VecDeque<(u64, LayoutIntent)>,
    opens: VecDeque<FileOpen>,
    /// The open whose whole-tab split is in flight.
    split_left: Option<FileOpen>,
    /// The mode asked of a window's pane, which it takes the next time it is found an edit pane.
    wanted: BTreeMap<i64, EditMode>,
    /// The default theme as last read or set here. Another session server may have set it since.
    default_theme: Option<PreviewTheme>,
}

impl PaneModel {
    /// A model with no pane, synced under restart `generation`.
    pub(crate) fn new(generation: u64) -> Self {
        Self {
            tree: None,
            bound: BTreeMap::new(),
            next_id: 1,
            active: None,
            zoomed: None,
            drawer: DrawerState::new(),
            drawer_share: DRAWER_SHARE,
            area: (0, 0),
            pending: PendingFocus::default(),
            restore: Restore::None,
            generation,
            restart: None,
            intents: VecDeque::new(),
            opens: VecDeque::new(),
            split_left: None,
            wanted: BTreeMap::new(),
            default_theme: None,
        }
    }

    /// The restart generation the model last synced under.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// The windows of the bound panes whose mode is [`EditMode::InPlace`], sorted ascending.
    pub(crate) fn in_place_wins(&self) -> Vec<i64> {
        let mut wins: Vec<i64> = self
            .bound
            .values()
            .filter(|b| b.mode == Some(EditMode::InPlace))
            .map(|b| b.win)
            .collect();
        wins.sort_unstable();
        wins
    }

    /// The model as a [`PaneLayout`] of version `0`.
    pub(crate) fn layout(&self) -> PaneLayout {
        let binding = |id: PaneId| {
            self.bound.get(&id).map(|b| PaneBinding {
                id,
                win: b.win,
                grid: b.grid,
                terminal: b.terminal,
                theme: b.theme,
                edit_mode: b.mode,
            })
        };
        let leaves = self.leaves();
        let panes = leaves
            .iter()
            .copied()
            .chain(self.drawer.id())
            .filter_map(binding)
            .collect();
        PaneLayout {
            version: 0,
            root: self.tree.as_ref().map(PaneTree::layout),
            drawer: self.drawer.id(),
            drawer_share: self.drawer_share,
            panes,
            active: self.active,
            zoomed: self.zoomed,
            restore: self.restore.phase(),
            default_theme: self.default_theme,
        }
    }

    /// Rule 10: when `generation` is not the one last synced under, notes the terminals the tree
    /// showed and whether the drawer was bound, and starts over with no pane.
    pub(crate) fn check_restart(&mut self, generation: u64) {
        if generation == self.generation {
            return;
        }
        self.generation = generation;
        let splits: Vec<TerminalId> = self
            .leaves()
            .iter()
            .filter_map(|id| self.bound.get(id).and_then(|b| b.terminal))
            .collect();
        let drawer = self.drawer.is_open();
        // A second restart before any pane bound keeps what the first noted.
        if !self.bound.is_empty() || self.restart.is_none() {
            self.restart = Some(RestartNote { splits, drawer });
        }
        self.tree = None;
        self.bound.clear();
        self.active = None;
        self.zoomed = None;
        self.drawer.clear();
        self.pending = PendingFocus::default();
        self.intents.clear();
        self.split_left = None;
        if matches!(
            self.restore,
            Restore::AwaitingDrawer { .. } | Restore::AwaitingZoom(_)
        ) {
            self.restore = Restore::Restored;
        }
    }

    /// One sync: rule 2's steps in order over `view` and the intents drained with it.
    pub(crate) fn sync(
        &mut self,
        view: &View,
        intents: Vec<(u64, LayoutIntent)>,
    ) -> Vec<PaneEffect> {
        let mut fx = Vec::new();
        self.check_restart(view.generation);
        self.intents.extend(intents);
        self.bind_first(view);
        // A rebuild ends the sync, its intents left for the next one.
        if self.restore_step(&mut fx) {
            return fx;
        }
        self.restart_steps(view, &mut fx);
        self.place_opens(view, &mut fx);
        self.apply_intents(view, &mut fx);
        self.close_gone(view);
        self.refresh_bindings(view);
        self.ask_default_theme(view, &mut fx);
        self.follow_active(view);
        fx
    }

    /// Applies a layout operation (rule 8).
    pub(crate) fn op(&mut self, op: PaneOp, view: &View) -> Vec<PaneEffect> {
        let mut fx = Vec::new();
        self.check_restart(view.generation);
        if !matches!(op, PaneOp::SetArea { .. }) {
            self.cancel_awaiting_drawer();
        }
        match op {
            PaneOp::Split(orientation) => {
                self.focus_neovim_on_active(&mut fx);
                fx.push(PaneEffect::Input(InputEvent::SplitPane { orientation }));
            }
            PaneOp::Close => {
                self.focus_neovim_on_active(&mut fx);
                fx.push(PaneEffect::Input(InputEvent::ClosePane));
            }
            PaneOp::Resize {
                path,
                boundary,
                fraction,
            } => {
                let area = self.area;
                if let Some(tree) = &mut self.tree {
                    tree.resize(&path, boundary, fraction, area);
                }
            }
            PaneOp::ResizeDrawer(share) => {
                if let Some(share) = drawer_share(share, self.area.1) {
                    self.drawer_share = share;
                }
            }
            PaneOp::Move { pane, target, edge } => {
                let moved = self.tree.as_ref().and_then(|t| t.moved(pane, target, edge));
                if let Some(tree) = moved.filter(|_| self.zoomed.is_none()) {
                    self.tree = Some(tree);
                }
            }
            PaneOp::Focus(pane) => self.focus_pane(pane, None, view, &mut fx),
            PaneOp::ToggleZoom => {
                self.apply_zoom(ZoomEvent::Toggle);
                if let Some(win) = self.zoomed.and_then(|z| self.win_of(z)) {
                    fx.push(PaneEffect::FocusWin {
                        win,
                        watched: false,
                    });
                }
            }
            PaneOp::ToggleDrawer => {
                self.apply_zoom(ZoomEvent::ToggleTerminal {
                    drawer: self.drawer.id(),
                });
                fx.push(PaneEffect::ToggleTerminal);
            }
            PaneOp::SetTheme { pane, theme } => {
                // A document pane takes a theme before it shows a page; a terminal pane never.
                let document = self.win_of(pane).is_some_and(|w| {
                    view.shows_page(w) || view.shows(w) == Some(Shows::Edit)
                });
                if let Some(target) = self.bound.get_mut(&pane).filter(|_| document) {
                    target.theme = Some(theme);
                    self.default_theme = Some(theme);
                    fx.push(PaneEffect::WriteDefaultTheme(theme));
                }
            }
            PaneOp::SetArea { cols, rows } => self.area = (cols, rows),
        }
        fx
    }

    /// Asks for the stored default when a bound pane shows a page with no theme yet. It is read
    /// anew each time, never kept, since every session server is a process of its own and
    /// another may have changed it.
    fn ask_default_theme(&self, view: &View, fx: &mut Vec<PaneEffect>) {
        let unthemed = |b: &Bound| b.theme.is_none() && view.shows_page(b.win);
        if self.default_theme.is_none() || self.bound.values().any(unthemed) {
            fx.push(PaneEffect::ReadDefaultTheme);
        }
    }

    /// The stored `default`, read for [`PaneEffect::ReadDefaultTheme`] with `view` read after
    /// it: every bound pane showing a page with no theme yet takes it.
    pub(crate) fn theme_new_pages(&mut self, default: PreviewTheme, view: &View) {
        self.default_theme = Some(default);
        for bound in self.bound.values_mut() {
            if bound.theme.is_none() && view.shows_page(bound.win) {
                bound.theme = Some(default);
            }
        }
    }

    /// Records saved tab `content`, as saved, to restore on a later sync, replacing an earlier
    /// request.
    pub(crate) fn request_restore(&mut self, content: &TabContent) {
        self.restore = Restore::Waiting {
            content: app_state::restored_tab(content),
            modes: restore::saved_modes(content),
        };
    }

    /// Queues `open` and places what may be placed now.
    pub(crate) fn place_file(&mut self, open: FileOpen, view: &View) -> Vec<PaneEffect> {
        let mut fx = Vec::new();
        self.check_restart(view.generation);
        self.opens.push_back(open);
        self.place_opens(view, &mut fx);
        fx
    }

    /// The window an other-pane command binds into from the active pane (rule 12): `Some(0)` for
    /// a split, `None` for nothing.
    pub(crate) fn other_pane_window(&self, side: OtherSide) -> Option<i64> {
        let target = match self.zoomed {
            Some(zoomed) => zoomed_other_pane_target(zoomed, self.drawer.id())?,
            None => other_pane_target(self.active?, side, self.tree.as_ref()?)?,
        };
        match target {
            OtherPaneTarget::Split => Some(0),
            OtherPaneTarget::Existing(pane) => self.win_of(pane).filter(|w| *w != 0),
        }
    }

    /// Gives each tree pane the mode what its window shows calls for, by `view`: an edit pane
    /// takes the mode asked of its window, and one first found an edit pane the mode a split or a
    /// restore gave it, else [`EditMode::Plain`]; a pane found a preview or a terminal drops its
    /// mode.
    pub(crate) fn settle_modes(&mut self, view: &View) {
        for id in self.leaves() {
            let Some(b) = self.bound.get_mut(&id) else {
                continue;
            };
            match view.shows(b.win) {
                None => {}
                Some(Shows::Preview | Shows::Terminal) => b.forget_mode(),
                Some(Shows::Edit) => {
                    let inherited = b.inherit.take();
                    if let Some(mode) = self.wanted.remove(&b.win) {
                        b.mode = Some(mode);
                    } else if b.mode.is_none() {
                        b.mode = Some(inherited.unwrap_or(EditMode::Plain));
                    }
                }
            }
        }
        let wins: Vec<i64> = self.bound.values().map(|b| b.win).collect();
        self.wanted.retain(|win, _| wins.contains(win));
    }

    /// Asks that the pane of window `win` be in `mode`: it takes it at the next
    /// [`settle_modes`](Self::settle_modes) that finds it an edit pane, whatever mode it has.
    pub(crate) fn want_mode(&mut self, win: i64, mode: EditMode) {
        self.wanted.insert(win, mode);
    }

    /// Drops what [`want_mode`](Self::want_mode) asked of window `win`.
    pub(crate) fn unwant_mode(&mut self, win: i64) {
        self.wanted.remove(&win);
    }

    /// The active pane's window and its mode, `None` for a pane that is no edit pane.
    pub(crate) fn active_mode(&self) -> Option<(i64, Option<EditMode>)> {
        let b = self.bound.get(&self.active?)?;
        Some((b.win, b.mode))
    }

    /// Whether window `win` is a terminal pane's or the drawer's, which no file is bound into.
    pub(crate) fn is_terminal_win(&self, win: i64) -> bool {
        self.pane_for_win(win).is_some_and(|pane| {
            self.drawer.is_drawer(pane) || self.bound.get(&pane).is_some_and(|b| b.terminal.is_some())
        })
    }

    /// The ticket of the watched `FocusWin` core just queued for the pending focus request.
    pub(crate) fn watch_sent(&mut self, ticket: u64) {
        self.pending.set_ticket(ticket);
    }

    /// The answer of the whole-tab split: its window, `0` for none, with `view` read after it.
    /// A window no pane holds becomes a leaf left of the whole tree, active; then the placing
    /// goes on.
    pub(crate) fn split_left_done(&mut self, win: i64, view: &View) -> Vec<PaneEffect> {
        let mut fx = Vec::new();
        let Some(open) = self.split_left.take() else {
            return fx;
        };
        if win != 0 && self.pane_for_win(win).is_none() && self.tree.is_some() {
            let id = self.alloc();
            if let Some(tree) = &mut self.tree {
                tree.split_root_left(id);
            }
            self.bind(id, win, view, view.reports);
            let previous = self.active;
            self.pending.request(id, win, view.active_win, previous, 0);
            self.set_active(id);
            if let Some((line, col)) = open.at {
                fx.push(PaneEffect::Input(InputEvent::OpenAt {
                    path: open.path.clone(),
                    line,
                    col,
                }));
            }
        }
        if let Some(wait) = open.wait {
            fx.push(PaneEffect::Wait {
                path: open.path,
                wait,
            });
        }
        self.place_opens(view, &mut fx);
        fx
    }

    /// The tree's leaves, depth-first.
    fn leaves(&self) -> Vec<PaneId> {
        self.tree.as_ref().map(PaneTree::leaves).unwrap_or_default()
    }

    /// Every pane shown unzoomed: the leaves, then the drawer.
    fn shown(&self) -> Vec<PaneId> {
        let mut panes = self.leaves();
        panes.extend(self.drawer.id());
        panes
    }

    fn alloc(&mut self) -> PaneId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn win_of(&self, pane: PaneId) -> Option<i64> {
        self.bound.get(&pane).map(|b| b.win)
    }

    fn pane_for_win(&self, win: i64) -> Option<PaneId> {
        self.bound
            .iter()
            .find(|(_, b)| b.win == win)
            .map(|(id, _)| *id)
    }

    fn bind(&mut self, id: PaneId, win: i64, view: &View, stamp: u64) {
        self.bound.insert(
            id,
            Bound {
                win,
                grid: view.grid_for_win(win),
                terminal: view.terminal(win),
                theme: None,
                stamp,
                mode: None,
                inherit: None,
            },
        );
    }

    /// The one setter of the active pane, which keeps the drawer's last editor.
    fn set_active(&mut self, pane: PaneId) {
        self.active = Some(pane);
        let is_leaf = self.tree.as_ref().is_some_and(|t| t.contains(pane));
        self.drawer.record_active(pane, is_leaf);
    }

    fn apply_zoom(&mut self, event: ZoomEvent) {
        let panes = self.shown();
        self.zoomed = zoomed_after(event, self.zoomed, self.active, &panes);
    }

    /// D-i: an operation or a placement while the reopened drawer has yet to bind drops the
    /// restore's pending zoom and focus.
    fn cancel_awaiting_drawer(&mut self) {
        if matches!(self.restore, Restore::AwaitingDrawer { .. }) {
            self.restore = Restore::Restored;
        }
    }

    /// Queues a `FocusWin` of the active pane's window, so a split or a close acts on it.
    ///
    /// Queued even when the snapshot's current window is already the pane's: a focus still in
    /// flight, such as a raw `focus_win` or a focus chord, leaves the snapshot on the window
    /// Neovim is leaving, and the operation must land where the active pane is. A focus of the
    /// window Neovim is on fires no autocommand.
    fn focus_neovim_on_active(&self, fx: &mut Vec<PaneEffect>) {
        if let Some(win) = self.active.and_then(|a| self.win_of(a)) {
            fx.push(PaneEffect::FocusWin {
                win,
                watched: false,
            });
        }
    }

    /// Makes `pane` active at once, unzooming when the zoom hides it, with a watched `FocusWin` of
    /// its window and a pending request, then queues `then`.
    fn focus_pane(
        &mut self,
        pane: PaneId,
        then: Option<InputEvent>,
        view: &View,
        fx: &mut Vec<PaneEffect>,
    ) {
        let Some(win) = self.win_of(pane) else {
            return;
        };
        fx.push(PaneEffect::FocusWin { win, watched: true });
        if let Some(event) = then {
            fx.push(PaneEffect::Input(event));
        }
        let previous = self.active;
        self.pending
            .request(pane, win, view.active_win, previous, 0);
        self.apply_zoom(ZoomEvent::FocusMove { target: Some(pane) });
        self.set_active(pane);
    }

    /// Rule 1: with no tree pane, binds the root leaf to Neovim's active window.
    fn bind_first(&mut self, view: &View) {
        if self.tree.is_some() {
            return;
        }
        let Some((win, _)) = initial_window(view.active_win, view.windows.iter().copied()) else {
            return;
        };
        if self.pane_for_win(win).is_some() {
            return;
        }
        let id = self.alloc();
        self.tree = Some(PaneTree::new(id));
        self.bind(id, win, view, view.reports);
        self.set_active(id);
    }

    /// Rule 10's second half: once a pane is bound and no restore waits, the terminals a restart
    /// noted go back.
    fn restart_steps(&mut self, view: &View, fx: &mut Vec<PaneEffect>) {
        if self.bound.is_empty() || self.restore.waits() {
            return;
        }
        let Some(note) = self.restart.take() else {
            return;
        };
        for step in terminal_restore(&note.splits, note.drawer, &view.live_terminals) {
            fx.push(match step {
                TerminalRestore::Split(id) => PaneEffect::BindTerminal(id),
                TerminalRestore::Drawer => PaneEffect::ToggleTerminal,
            });
        }
    }

    /// Rule 11: places the queued opens, in order, while they may be placed.
    fn place_opens(&mut self, view: &View, fx: &mut Vec<PaneEffect>) {
        while self.split_left.is_none() && self.may_place(view) {
            let Some(open) = self.opens.pop_front() else {
                return;
            };
            self.place(open, view, fx);
        }
    }

    fn may_place(&self, view: &View) -> bool {
        let Some(tree) = &self.tree else {
            return false;
        };
        !self.restore.waits()
            && view.alive
            && tree.leaves().iter().all(|id| {
                self.win_of(*id).is_some_and(|win| {
                    view.buffers.contains_key(&win) || view.previews.contains_key(&win)
                })
            })
    }

    fn place(&mut self, open: FileOpen, view: &View, fx: &mut Vec<PaneEffect>) {
        self.cancel_awaiting_drawer();
        let choice = choose_pane(&self.tab_content(view), &open.path, open.wait.is_some());
        let awaiting_zoom = matches!(self.restore, Restore::AwaitingZoom(_));
        if choice.unzoom || awaiting_zoom {
            self.apply_zoom(ZoomEvent::OpenFile);
            if awaiting_zoom {
                self.restore = Restore::Restored;
            }
        }
        let leaves = self.leaves();
        let open_event = |path: &PathBuf, at: Option<(u64, u64)>| match at {
            Some((line, col)) => InputEvent::OpenAt {
                path: path.clone(),
                line,
                col,
            },
            None => InputEvent::Open { path: path.clone() },
        };
        match choice.placement {
            PanePlacement::Focus(i) => {
                if let Some(&pane) = leaves.get(i) {
                    let then = open.at.map(|at| open_event(&open.path, Some(at)));
                    self.focus_pane(pane, then, view, fx);
                }
            }
            PanePlacement::Open(i) | PanePlacement::Convert(i) => {
                if let Some(&pane) = leaves.get(i) {
                    let then = Some(open_event(&open.path, open.at));
                    self.focus_pane(pane, then, view, fx);
                }
            }
            PanePlacement::Preview(i) => {
                if let Some(&pane) = leaves.get(i) {
                    self.focus_pane(pane, None, view, fx);
                    if let Some(win) = self.win_of(pane) {
                        fx.push(PaneEffect::Preview {
                            win,
                            path: open.path.clone(),
                            fallback: open_event(&open.path, open.at),
                        });
                    }
                }
            }
            PanePlacement::SplitLeft => {
                fx.push(PaneEffect::SplitLeft {
                    path: open.path.clone(),
                });
                self.split_left = Some(open);
                return;
            }
        }
        if let Some(wait) = open.wait {
            fx.push(PaneEffect::Wait {
                path: open.path,
                wait,
            });
        }
    }

    /// The tab as §5.2 reads it: the tree's leaves as panes, the active leaf as `focused` and the
    /// zoom as `zoomed`.
    fn tab_content(&self, view: &View) -> TabContent {
        let pane_ref = |pane: Option<PaneId>| {
            let pane = pane?;
            if self.drawer.is_drawer(pane) {
                return Some(PaneRef::Drawer);
            }
            self.leaves()
                .iter()
                .position(|id| *id == pane)
                .map(PaneRef::Pane)
        };
        TabContent {
            root: self
                .tree
                .as_ref()
                .map(|tree| self.content_node(&tree.layout(), view)),
            focused: pane_ref(self.active),
            zoomed: pane_ref(self.zoomed),
            ..TabContent::default()
        }
    }

    fn content_node(&self, node: &LayoutNode, view: &View) -> Node {
        match node {
            LayoutNode::Leaf(id) => Node::Pane(self.content_pane(*id, view)),
            LayoutNode::Split {
                orientation,
                weights,
                children,
            } => Node::Layout(app_state::Layout {
                orientation: match orientation {
                    SplitOrientation::Horizontal => PaneOrientation::Horizontal,
                    SplitOrientation::Vertical => PaneOrientation::Vertical,
                },
                weights: weights.clone(),
                children: children
                    .iter()
                    .map(|child| self.content_node(child, view))
                    .collect(),
            }),
        }
    }

    fn content_pane(&self, pane: PaneId, view: &View) -> Pane {
        let edit = |path: String| Pane::Edit {
            path,
            cursor: None,
            top_line: None,
            in_place: false,
            theme: PreviewTheme::Traditional,
        };
        let Some(win) = self.win_of(pane) else {
            return edit(String::new());
        };
        let buffer = view.buffers.get(&win);
        if buffer.is_some_and(|b| b.terminal.is_some()) {
            return Pane::Terminal {
                path: String::new(),
                number: None,
                name: None,
            };
        }
        if let Some(source) = view.previews.get(&win) {
            return Pane::Preview {
                path: source.to_string_lossy().into_owned(),
                scroll: None,
                theme: self
                    .bound
                    .get(&pane)
                    .and_then(|b| b.theme)
                    .unwrap_or_default(),
            };
        }
        edit(
            buffer
                .and_then(|b| b.path.as_ref())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )
    }

    fn apply_intents(&mut self, view: &View, fx: &mut Vec<PaneEffect>) {
        while let Some((stamp, intent)) = self.intents.pop_front() {
            match intent {
                LayoutIntent::Split {
                    orientation,
                    from,
                    win,
                } => self.apply_split(orientation, from, win, stamp, view),
                LayoutIntent::FocusDir { dir, from } => {
                    let Some(tree) = &self.tree else {
                        continue;
                    };
                    let from = self.pane_for_win(from).or(self.active);
                    let Some(origin) = focus_origin(self.zoomed, from) else {
                        continue;
                    };
                    let target = focus_target(tree, origin, dir, self.drawer);
                    self.apply_zoom(ZoomEvent::FocusMove { target });
                    if let Some(win) = target.and_then(|t| self.win_of(t)) {
                        fx.push(PaneEffect::FocusWin {
                            win,
                            watched: false,
                        });
                    }
                }
                LayoutIntent::DrawerOpen { win } => self.bind_drawer(win, stamp, view),
            }
        }
    }

    /// Rule 3.
    fn apply_split(
        &mut self,
        orientation: SplitOrientation,
        from: i64,
        win: i64,
        stamp: u64,
        view: &View,
    ) {
        if self.pane_for_win(win).is_some() {
            return;
        }
        let Some(target) = self.pane_for_win(from).or(self.active) else {
            return;
        };
        if self.drawer.is_drawer(target) || !self.tree.as_ref().is_some_and(|t| t.contains(target))
        {
            return;
        }
        self.apply_zoom(ZoomEvent::Split);
        let id = self.alloc();
        if let Some(tree) = &mut self.tree {
            tree.split(target, id, orientation);
        }
        self.bind(id, win, view, stamp);
        self.inherit_mode(id, target);
        self.set_active(id);
    }

    /// Gives `pane`, just split from `from`, the mode `from` has or would take, for `pane` to
    /// take when a report first shows it an edit pane.
    fn inherit_mode(&mut self, pane: PaneId, from: PaneId) {
        let mode = self.bound.get(&from).and_then(|b| b.mode.or(b.inherit));
        if let Some(b) = self.bound.get_mut(&pane) {
            b.inherit = mode;
        }
    }

    /// Rule 4, with the restore's clause when it waits for the drawer.
    fn bind_drawer(&mut self, win: i64, stamp: u64, view: &View) {
        if self.drawer.is_open() || self.pane_for_win(win).is_some() {
            return;
        }
        self.apply_zoom(ZoomEvent::DrawerOpen);
        let id = self.alloc();
        self.drawer.bind(id);
        self.bind(id, win, view, stamp);
        let Restore::AwaitingDrawer {
            zoom,
            focus,
            ticket,
        } = self.restore
        else {
            self.set_active(id);
            return;
        };
        if zoom == Some(RestoreTarget::Drawer) {
            self.apply_zoom(ZoomEvent::Restore(id));
        }
        self.restore = match zoom {
            Some(RestoreTarget::Pane(leaf)) => Restore::AwaitingZoom(leaf),
            _ => Restore::Restored,
        };
        let leaf = match focus {
            Some(RestoreTarget::Pane(leaf)) => self.win_of(leaf).map(|w| (leaf, w)),
            _ => None,
        };
        let Some((leaf, leaf_win)) = leaf else {
            self.set_active(id);
            return;
        };
        self.set_active(leaf);
        if let Some(ticket) = ticket {
            self.pending
                .request(leaf, leaf_win, view.active_win, Some(id), ticket);
        }
    }

    /// Rule 6: closes every pane whose grid is gone, or whose window a report applied after its
    /// stamp did not list.
    fn close_gone(&mut self, view: &View) {
        let closed: Vec<PaneId> = self
            .bound
            .iter()
            .filter(|(_, b)| {
                b.grid.is_some_and(|g| !view.grids.contains(&g))
                    || (view.reports > b.stamp && !view.reported.contains(&b.win))
            })
            .map(|(id, _)| *id)
            .collect();
        if closed.is_empty() {
            return;
        }
        for id in &closed {
            self.bound.remove(id);
            if self.drawer.is_drawer(*id) {
                self.drawer.clear();
                continue;
            }
            let last = self.tree.as_ref().is_some_and(|t| t.leaves() == [*id]);
            if last {
                self.tree = None;
            } else if let Some(tree) = &mut self.tree {
                tree.remove(*id);
            }
        }
        self.apply_zoom(ZoomEvent::PanesChanged);
        if self.active.is_some_and(|a| closed.contains(&a)) {
            self.active = None;
            if let Some(first) = self.leaves().first().copied() {
                self.set_active(first);
            }
        }
    }

    /// Resolves each pane's grid still unknown, and takes each reported window's session.
    fn refresh_bindings(&mut self, view: &View) {
        for b in self.bound.values_mut() {
            if b.grid.is_none() {
                b.grid = view.grid_for_win(b.win);
            }
            if let Some(buffer) = view.buffers.get(&b.win) {
                b.terminal = buffer.terminal;
            }
        }
    }

    /// Rule 7: follows Neovim's window, unless a focus request holds.
    fn follow_active(&mut self, view: &View) {
        let target = view
            .active_win
            .and_then(|w| self.pane_for_win(w))
            .or_else(|| {
                self.bound
                    .iter()
                    .find(|(_, b)| b.grid == Some(view.cursor_grid))
                    .map(|(id, _)| *id)
            });
        let refused = self
            .pending
            .ticket()
            .is_some_and(|t| view.refused == Some(t));
        let bound = &self.bound;
        match self
            .pending
            .hold(view.active_win, refused, |p| bound.contains_key(&p))
        {
            FocusHold::Hold => return,
            FocusHold::Refused(previous) => {
                if let Some(previous) = previous.filter(|p| self.bound.contains_key(p)) {
                    self.set_active(previous);
                }
            }
            FocusHold::Follow => {}
        }
        if let Restore::AwaitingZoom(leaf) = self.restore {
            if target == Some(leaf) {
                self.apply_zoom(ZoomEvent::Restore(leaf));
                self.restore = Restore::Restored;
            }
        }
        self.apply_zoom(ZoomEvent::FocusMove { target });
        if let Some(target) = target {
            if self.active != Some(target) {
                self.set_active(target);
            }
        }
    }
}

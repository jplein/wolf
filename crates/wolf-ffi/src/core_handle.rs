//! The methods of [`WolfCoreHandle`], and the helpers that map the bridge's input events and
//! terminal targets into `wolf_core`'s.

use std::cell::RefCell;
use std::path::PathBuf;

use crate::discriminants::{
    close_tab_answer, kind, liveness, mouse_action, mouse_button, orientation, scroll_dir,
    sidebar_mode, terminal_mods, terminal_mouse_kind, terminal_target, unsaved_answer,
};
use crate::panes::pane_edge_from_ffi;
use crate::{
    clamp_u16, guarded, registered_filesearch_wake, registered_search_wake, registered_tree_wake,
    registered_wake, FfiAppTab, FfiBufferPicker, FfiCmdline, FfiColor, FfiCommand,
    FfiCommandPalette, FfiDropTarget, FfiEndReply, FfiFileSearch, FfiFrame, FfiGridFrame,
    FfiGridSize, FfiHistoryEntry, FfiInPlace, FfiInPlaceFrame, FfiKeyEvent, FfiLayoutIntent,
    FfiMouseEvent, FfiOpenItem, FfiPageMouse, FfiPaneLayout, FfiPaneStatus, FfiPreview,
    FfiPreviewAsset, FfiPum, FfiPushedBody, FfiScrollEvent, FfiScrollRows, FfiSearch,
    FfiSessionEnder, FfiTerminalFrame, FfiTerminalInfo, FfiToast, FfiViewport, FfiWinBuffer,
    FfiWinInfo, FfiWindowCursor, HandleCore, WolfCoreHandle,
};
use wolf_core::app_state as app;
use wolf_core::markdown::{pager, presentation, preview_colour_properties, projection, raw_text};
#[cfg(doc)]
use wolf_core::WolfCore;
use wolf_core::{
    drop_target, may_drag_pane, CloseTabAnswer, Command, CommandMru, InputEvent, Key, KeyEvent,
    Liveness, MouseAction, MouseButton, MouseEvent, OpenTarget, OtherSide, PaneOp, PaneRect,
    PreviewTheme, ScrollDirection, ScrollEvent, SearchOptions, SessionId, SplitOrientation, TabId,
    TerminalCommand, TerminalId, TerminalMouseEvent, TerminalMouseKind, TerminalScrollEvent,
    TerminalTarget, UnsavedAnswer, COMMAND_SPECS,
};

impl WolfCoreHandle {
    /// The per-core wake-routing identity token (minted fresh per handle). The front-end
    /// registers ONE process-global wake callback per channel and looks this token up to route
    /// each wake to the right window.
    #[must_use]
    pub fn wake_token(&self) -> u64 {
        guarded(Some(self), 0, || self.wake_token)
    }

    /// Reads the current render-state snapshot into an owned [`FfiFrame`].
    #[must_use]
    pub fn read_frame(&self) -> FfiFrame {
        guarded(Some(self), FfiFrame::empty(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiFrame::empty();
            };
            let snapshot = core.read_snapshot();
            FfiFrame::from_snapshot(&snapshot)
        })
    }

    /// Maps `ev` into a [`wolf_core::KeyEvent`] and forwards it to Neovim.
    pub fn send_key(&self, ev: FfiKeyEvent) {
        guarded(Some(self), (), || {
            if let Some(key) = key_event_from_ffi(&ev) {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.send_input(InputEvent::Key(key));
                }
            }
        })
    }

    /// Maps `ev` into a [`wolf_core::MouseEvent`] and forwards it to Neovim
    /// (`nvim_input_mouse` targeting `ev.grid` with grid-local row/col). A no-op on
    /// an unrecognized button/action discriminant or once the core is shut down.
    pub fn send_mouse(&self, ev: FfiMouseEvent) {
        guarded(Some(self), (), || {
            if let Some(mouse) = mouse_event_from_ffi(&ev) {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.send_mouse(mouse);
                }
            }
        })
    }

    /// Maps `ev` into a [`wolf_core::ScrollEvent`] and forwards it to Neovim
    /// (`nvim_input_mouse("wheel", …)`). A no-op on an unrecognized direction
    /// discriminant or once the core is shut down.
    pub fn send_scroll(&self, ev: FfiScrollEvent) {
        guarded(Some(self), (), || {
            if let Some(scroll) = scroll_event_from_ffi(&ev) {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.send_scroll(scroll);
                }
            }
        })
    }

    /// Makes screen row `row` of window `win`'s document its first visible row, as a scrollbar's
    /// drag or click asks, through [`WolfCore::scroll_to_row`]. A no-op once the core is shut
    /// down.
    pub fn scroll_to_row(&self, win: i64, row: u64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.scroll_to_row(win, row);
            }
        })
    }

    /// Reads the per-grid render-state snapshot for `grid` into an owned
    /// [`FfiFrame`], resolving and copying every cell.
    ///
    /// The painter reads [`grid_frame`](Self::grid_frame), which copies no cell, and a site that
    /// needs only a size, the default colours, the cursor's grid or a viewport reads that
    /// accessor. An absent grid (e.g. a closed window) yields an empty `0x0` frame.
    #[must_use]
    pub fn read_frame_for_grid(&self, grid: u64) -> FfiFrame {
        guarded(Some(self), FfiFrame::empty(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiFrame::empty();
            };
            let snapshot = core.read_snapshot();
            FfiFrame::from_snapshot_grid(&snapshot, grid)
        })
    }

    /// Grid `grid`'s size in cells, read without packing its cells; `0x0` for an absent grid or
    /// a shut-down core.
    #[must_use]
    pub fn grid_size(&self, grid: u64) -> FfiGridSize {
        guarded(Some(self), FfiGridSize::empty(), || {
            let borrow = self.core.borrow();
            let size = borrow
                .as_ref()
                .and_then(|core| core.read_snapshot().grid(grid).map(|g| (g.cols, g.rows)));
            let (cols, rows) = size.unwrap_or_default();
            FfiGridSize {
                cols: clamp_u16(cols),
                rows: clamp_u16(rows),
            }
        })
    }

    /// The editor's default foreground, which a highlight without one resolves to; unset until
    /// Neovim reports it, and once the core is shut down.
    #[must_use]
    pub fn default_fg(&self) -> FfiColor {
        guarded(Some(self), FfiColor::unset(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiColor::unset();
            };
            FfiColor::from_opt(core.read_snapshot().highlights.defaults.fg)
        })
    }

    /// The editor's default background, which fills the padding and the statusbar strips; unset
    /// until Neovim reports it, and once the core is shut down.
    #[must_use]
    pub fn default_bg(&self) -> FfiColor {
        guarded(Some(self), FfiColor::unset(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiColor::unset();
            };
            FfiColor::from_opt(core.read_snapshot().highlights.defaults.bg)
        })
    }

    /// The grid the cursor is on, which a pane compares with its own; 0 once the core is shut
    /// down.
    #[must_use]
    pub fn cursor_grid(&self) -> u64 {
        guarded(Some(self), 0, || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return 0;
            };
            core.read_snapshot().cursor.grid
        })
    }

    /// The viewport of the window drawing into `grid`; all `0` when no window does or the core is
    /// shut down.
    #[must_use]
    pub fn grid_viewport(&self, grid: u64) -> FfiViewport {
        guarded(Some(self), FfiViewport::empty(), || {
            let borrow = self.core.borrow();
            let viewport = borrow
                .as_ref()
                .and_then(|core| core.read_snapshot().windows.get(&grid).map(|w| w.viewport))
                .unwrap_or_default();
            FfiViewport {
                topline: viewport.topline,
                botline: viewport.botline,
                curline: viewport.curline,
                linecount: viewport.linecount,
            }
        })
    }

    /// Window `win`'s document in screen rows, its [`wolf_core::Snapshot::scroll_rows`] entry,
    /// which a scrollbar is measured in; all `0` when no count holds the window or the core is
    /// shut down.
    #[must_use]
    pub fn scroll_rows_for_win(&self, win: i64) -> FfiScrollRows {
        guarded(Some(self), FfiScrollRows::empty(), || {
            let borrow = self.core.borrow();
            let rows = borrow
                .as_ref()
                .and_then(|core| core.read_snapshot().scroll_rows.get(&win).copied())
                .unwrap_or_default();
            FfiScrollRows {
                total: rows.total,
                above: rows.above,
                height: rows.height,
            }
        })
    }

    /// Grid `grid`'s published frame and the snapshot's highlight table, both shared rather than
    /// copied, and the cursor when it is on `grid`; the empty frame for an absent grid or a
    /// shut-down core.
    #[must_use]
    pub fn grid_frame(&self, grid: u64) -> FfiGridFrame {
        guarded(Some(self), FfiGridFrame::default(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiGridFrame::default();
            };
            FfiGridFrame::from_snapshot(&core.read_snapshot(), grid)
        })
    }

    /// The snapshot's change counter, [`wolf_core::Snapshot::generation`]: every change to the
    /// snapshot advances it, a flush and each out-of-band facet alike, so a wake that leaves it
    /// where the front-end last read it changed nothing the snapshot holds. `0` once the core is
    /// shut down.
    #[must_use]
    pub fn snapshot_generation(&self) -> u64 {
        guarded(Some(self), 0, || {
            self.core
                .borrow()
                .as_ref()
                .map_or(0, |core| core.read_snapshot().generation)
        })
    }

    /// Requests a grid resize.
    pub fn resize(&self, cols: u16, rows: u16) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.resize(cols, rows);
            }
        })
    }

    /// Requests a per-grid resize of a single window `grid` (in cells). A no-op
    /// once the core has been shut down.
    pub fn resize_grid(&self, grid: u64, cols: u16, rows: u16) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.resize_grid(grid, cols, rows);
            }
        })
    }

    /// Drains and returns all pending layout intents (splits + focus-direction
    /// moves) in arrival order, each mapped into an opaque [`FfiLayoutIntent`].
    /// Returns an empty `Vec` when the core is gone.
    ///
    /// A caller that reads [`pane_layout`](Self::pane_layout) never calls this: core's pane
    /// model takes the same intents through [`sync_panes`](Self::sync_panes).
    #[must_use]
    pub fn drain_intents(&self) -> Vec<FfiLayoutIntent> {
        guarded(Some(self), Vec::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return Vec::new();
            };
            core.drain_intents()
                .into_iter()
                .map(FfiLayoutIntent::from_intent)
                .collect()
        })
    }

    /// Whether a layout intent waits for [`drain_intents`](Self::drain_intents), which a wake
    /// that moved no [`snapshot_generation`](Self::snapshot_generation) can still bring.
    /// `false` once the core is shut down.
    #[must_use]
    pub fn has_pending_intents(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.has_pending_intents())
        })
    }

    /// Drains and returns all pending user-triggered commands in arrival order,
    /// each mapped into an opaque [`FfiCommand`]. Returns an empty `Vec` when the
    /// core is gone.
    #[must_use]
    pub fn drain_commands(&self) -> Vec<FfiCommand> {
        guarded(Some(self), Vec::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return Vec::new();
            };
            core.drain_commands()
                .into_iter()
                .map(FfiCommand::from_command)
                .collect()
        })
    }

    /// Returns ALL windows nvim currently reports (the Swift side filters live
    /// editor windows, mirroring the GNOME reading of `snapshot.windows`). Returns
    /// an empty `Vec` when the core is gone.
    #[must_use]
    pub fn windows(&self) -> Vec<FfiWinInfo> {
        guarded(Some(self), Vec::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return Vec::new();
            };
            let snapshot = core.read_snapshot();
            snapshot
                .windows
                .values()
                .map(FfiWinInfo::from_win_info)
                .collect()
        })
    }

    /// Returns the grid id bound to window handle `win`, or 0 if no window maps to
    /// it (e.g. it was closed) or the core is gone.
    #[must_use]
    pub fn grid_for_win(&self, win: i64) -> u64 {
        guarded(Some(self), 0, || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return 0;
            };
            core.read_snapshot().grid_for_win(win).unwrap_or(0)
        })
    }

    /// Returns the currently active Neovim window handle, or 0 if not yet known or
    /// the core is gone.
    #[must_use]
    pub fn active_win(&self) -> i64 {
        guarded(Some(self), 0, || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return 0;
            };
            core.read_snapshot().active_win.unwrap_or(0)
        })
    }

    /// Realizes `tab`'s root in the current tabpage's single starting window,
    /// returning the resulting window handles in DFS/leaf order.
    ///
    /// Rust renders the spec with [`app::tab_rebuild_spec`], so no front-end renders
    /// it. It checks no file, so pass it [`FfiAppTab::restored`]'s output. Delegates
    /// to [`WolfCore::rebuild_layout`], which drives the `wolf_rebuild_layout` Lua
    /// helper (`:split`/`:vsplit` + `:edit`). Blocks briefly on the captive nvim; an
    /// empty `Vec` when the tab has no root, on error, or when the core is gone.
    /// nvim produces only the window COUNT + TOPOLOGY + per-window BUFFER; sizes
    /// come from the front-end's weights.
    ///
    /// When it returns, [`win_buffer`](Self::win_buffer) and [`previews`](Self::previews)
    /// already report every returned window, so a state commit straight after it reads
    /// the restored files rather than the startup buffer.
    #[must_use]
    pub fn rebuild_tab(&self, tab: &FfiAppTab) -> Vec<i64> {
        guarded(Some(self), Vec::new(), || {
            let Some(spec) = app::tab_rebuild_spec(&tab.content) else {
                return Vec::new();
            };
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return Vec::new();
            };
            core.rebuild_layout(&spec)
        })
    }

    /// Takes `item`'s wait and hands it to this core through [`WolfCore::wait_on`], for the
    /// item's file. An item with no wait is a no-op; one whose target is not a file, or a core
    /// that has been shut down, ends the wait with `1`.
    pub fn wait_on(&self, item: &FfiOpenItem) {
        guarded(Some(self), (), || {
            let Some(wait) = item.wait.borrow_mut().take() else {
                return;
            };
            let borrow = self.core.borrow();
            match (borrow.as_ref(), &item.target) {
                (Some(core), OpenTarget::File(path)) => core.wait_on(path, wait),
                _ => drop(wait),
            }
        })
    }

    /// Advances core's pane model through [`WolfCore::sync_panes`] and answers whether the
    /// published layout changed; `false` once the core is shut down.
    pub fn sync_panes(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.sync_panes())
        })
    }

    /// The pane layout last published, through [`WolfCore::pane_layout`]; version `0` with no
    /// tree once the core is shut down.
    #[must_use]
    pub fn pane_layout(&self) -> FfiPaneLayout {
        guarded(Some(self), FfiPaneLayout::empty(), || {
            self.core
                .borrow()
                .as_ref()
                .map_or_else(FfiPaneLayout::empty, |core| {
                    FfiPaneLayout::new(core.pane_layout())
                })
        })
    }

    /// Splits the active pane along `orientation`, an `orientation` discriminant; an unknown
    /// value does nothing.
    pub fn pane_split(&self, orientation: u8) {
        guarded(Some(self), (), || {
            let split = match orientation {
                orientation::HORIZONTAL => SplitOrientation::Horizontal,
                orientation::VERTICAL => SplitOrientation::Vertical,
                _ => return,
            };
            self.pane_op(PaneOp::Split(split));
        })
    }

    /// Closes the active pane, as Neovim decides.
    pub fn pane_close(&self) {
        guarded(Some(self), (), || self.pane_op(PaneOp::Close))
    }

    /// Zooms the active pane, or unzooms.
    pub fn pane_toggle_zoom(&self) {
        guarded(Some(self), (), || self.pane_op(PaneOp::ToggleZoom))
    }

    /// Opens, focuses or hides the drawer.
    pub fn pane_toggle_drawer(&self) {
        guarded(Some(self), (), || self.pane_op(PaneOp::ToggleDrawer))
    }

    /// Moves divider `boundary` of the split at `path`, the child indices from the root, so its
    /// left or top child takes `fraction` of the pair.
    pub fn pane_resize(&self, path: Vec<u32>, boundary: u32, fraction: f64) {
        guarded(Some(self), (), || {
            let widen = |i: u32| usize::try_from(i).unwrap_or(usize::MAX);
            self.pane_op(PaneOp::Resize {
                path: path.into_iter().map(widen).collect(),
                boundary: widen(boundary),
                fraction,
            });
        })
    }

    /// Sets the drawer's share of the pane area's height.
    pub fn pane_resize_drawer(&self, share: f64) {
        guarded(Some(self), (), || self.pane_op(PaneOp::ResizeDrawer(share)))
    }

    /// Makes pane `pane` active at once, unzooming when the zoom hides it, and moves Neovim to
    /// its window.
    pub fn pane_focus(&self, pane: u64) {
        guarded(Some(self), (), || self.pane_op(PaneOp::Focus(pane)))
    }

    /// Sets the active pane's theme to the theme of the Preview Theme command whose
    /// `command_kind` discriminant is `command_kind`, and makes it the default, through
    /// [`PaneOp::SetTheme`]. Nothing for another command, with no active pane, for a pane that
    /// shows no page, or once the core is shut down.
    pub fn apply_preview_theme_command(&self, command_kind: u8) {
        guarded(Some(self), (), || {
            let theme = COMMAND_SPECS
                .iter()
                .map(|spec| spec.command)
                .find(|c| FfiCommand::from_command(*c).kind() == command_kind)
                .and_then(Command::preview_theme);
            let active = self
                .core
                .borrow()
                .as_ref()
                .and_then(|core| core.pane_layout().active);
            if let (Some(theme), Some(pane)) = (theme, active) {
                self.pane_op(PaneOp::SetTheme { pane, theme });
            }
        })
    }

    /// Sets pane `pane`'s theme to the theme whose [`PreviewTheme::name`] is `theme`, and makes it
    /// the default, through [`PaneOp::SetTheme`]. Nothing for a name no theme has, for a pane that
    /// shows no page, or once the core is shut down.
    pub fn pane_set_theme(&self, pane: u64, theme: String) {
        guarded(Some(self), (), || {
            let named = PreviewTheme::ALL.into_iter().find(|t| t.name() == theme);
            if let Some(theme) = named {
                self.pane_op(PaneOp::SetTheme { pane, theme });
            }
        })
    }

    /// Reports the pane area's size in cells, which a resize keeps the smallest pane in.
    pub fn pane_set_area(&self, cols: u16, rows: u16) {
        guarded(Some(self), (), || {
            self.pane_op(PaneOp::SetArea { cols, rows })
        })
    }

    /// Moves tree pane `pane` to `edge`, a `pane_edge` discriminant, of tree pane `target`, as
    /// [`PaneOp::Move`] does; an unknown edge does nothing.
    pub fn pane_move(&self, pane: u64, target: u64, edge: u8) {
        guarded(Some(self), (), || {
            if let Some(edge) = pane_edge_from_ffi(edge) {
                self.pane_op(PaneOp::Move { pane, target, edge });
            }
        })
    }

    /// Whether a drag of pane `pane` may start in the published layout, by
    /// [`may_drag_pane`]; `false` once the core is shut down.
    #[must_use]
    pub fn pane_may_drag(&self, pane: u64) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| may_drag_pane(&core.pane_layout(), pane))
        })
    }

    /// The drop target of a drag of `dragged` with the pointer at `(x, y)`, by [`drop_target`]
    /// over the published layout. `rects` holds four values per pane of `panes`, its x, y, width
    /// and height in the pointer's coordinate space, and a pane past the last whole four has no
    /// rectangle. Not `found` for no target, and once the core is shut down.
    #[must_use]
    pub fn pane_drop_target(
        &self,
        panes: Vec<u64>,
        rects: Vec<f64>,
        dragged: u64,
        x: f64,
        y: f64,
    ) -> FfiDropTarget {
        guarded(Some(self), FfiDropTarget::none(), || {
            let shown: Vec<(u64, PaneRect)> = panes
                .into_iter()
                .zip(rects.chunks_exact(4))
                .filter_map(|(pane, r)| match *r {
                    [x, y, w, h] => Some((pane, PaneRect { x, y, w, h })),
                    _ => None,
                })
                .collect();
            let target = self
                .core
                .borrow()
                .as_ref()
                .and_then(|core| drop_target(&core.pane_layout(), &shown, dragged, (x, y)));
            FfiDropTarget::from_target(target)
        })
    }

    /// Opens `path` in the pane core's pane model chooses, through [`WolfCore::place_file`], at
    /// 1-based `line` and `col` when `line` is not `0`. A no-op once the core is shut down.
    pub fn place_file(&self, path: String, line: u64, col: u64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.place_file(PathBuf::from(path), position(line, col), None);
            }
        })
    }

    /// As [`place_file`](Self::place_file), taking `item`'s wait, as [`wait_on`](Self::wait_on)
    /// does, and handing it to the tab once the file is placed. A core that has been shut down
    /// drops the wait, which ends it with `1`.
    pub fn place_file_waiting(&self, path: String, line: u64, col: u64, item: &FfiOpenItem) {
        guarded(Some(self), (), || {
            let wait = item.wait.borrow_mut().take();
            match self.core.borrow().as_ref() {
                Some(core) => core.place_file(PathBuf::from(path), position(line, col), wait),
                None => drop(wait),
            }
        })
    }

    /// The window Preview or Edit in Another Pane binds into, preferring the right-hand side
    /// when `prefer_right`, through [`WolfCore::other_pane_window`]: `Some(0)` to split, and
    /// `None` from the drawer, with no pane, or once the core is shut down.
    #[must_use]
    pub fn other_pane_window(&self, prefer_right: bool) -> Option<i64> {
        guarded(Some(self), None, || {
            let side = if prefer_right {
                OtherSide::Right
            } else {
                OtherSide::Left
            };
            self.core
                .borrow()
                .as_ref()
                .and_then(|core| core.other_pane_window(side))
        })
    }

    /// Hands `op` to [`WolfCore::pane_op`]; a no-op once the core is shut down.
    fn pane_op(&self, op: PaneOp) {
        if let Some(core) = self.core.borrow().as_ref() {
            core.pane_op(op);
        }
    }

    /// Restores saved tab `tab`, as saved, never [`FfiAppTab::restored`]'s, into core's pane model
    /// through [`WolfCore::restore_panes`], which applies `app_state::restored_tab` itself and
    /// reads each edit pane's saved mode before it. A no-op once the core is shut down.
    pub fn restore_panes(&self, tab: &FfiAppTab) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.restore_panes(&tab.content);
            }
        })
    }

    /// Hands core `tab`, as saved, through [`WolfCore::seed_tab`]: the tab it writes until it
    /// captures its own. A no-op once the core is shut down.
    pub fn seed_tab(&self, tab: &FfiAppTab) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.seed_tab(tab.to_tab());
            }
        })
    }

    /// Whether the tab has a folder, through [`WolfCore::set_has_folder`]. A no-op once the core
    /// is shut down.
    pub fn set_has_folder(&self, has_folder: bool) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.set_has_folder(has_folder);
            }
        })
    }

    /// The tab's sidebar, through [`WolfCore::set_sidebar`]. A `mode` of `sidebar_mode::UNSET`
    /// or an unknown one hands `visible` alone, with every other field `None`; `TREE` or `SEARCH`
    /// hands every field, `query` included when it is `""`. A no-op once the core is shut down.
    pub fn set_sidebar(
        &self,
        visible: bool,
        mode: u8,
        query: String,
        case_sensitive: bool,
        use_regex: bool,
        all_files: bool,
    ) {
        guarded(Some(self), (), || {
            let mode = match mode {
                sidebar_mode::TREE => Some(app::SidebarMode::Tree),
                sidebar_mode::SEARCH => Some(app::SidebarMode::Search),
                _ => None,
            };
            let sidebar = match mode {
                Some(mode) => app::Sidebar {
                    visible,
                    mode: Some(mode),
                    query: Some(query),
                    case_sensitive: Some(case_sensitive),
                    use_regex: Some(use_regex),
                    all_files: Some(all_files),
                },
                None => app::Sidebar {
                    visible,
                    ..app::Sidebar::default()
                },
            };
            if let Some(core) = self.core.borrow().as_ref() {
                core.set_sidebar(sidebar);
            }
        })
    }

    /// The scroll preview window `win` reports, through [`WolfCore::set_preview_scroll`]. A
    /// no-op once the core is shut down.
    pub fn set_preview_scroll(&self, win: i64, scroll: f64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.set_preview_scroll(win, scroll);
            }
        })
    }

    /// Captures every pane's view and saves the tab, through [`WolfCore::capture_views`]. A
    /// no-op once the core is shut down.
    pub fn capture_views(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.capture_views();
            }
        })
    }

    /// Whether core has a saved tab ([`WolfCore::saved_tab`]); `false` once shut down.
    #[must_use]
    pub fn has_saved_tab(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.saved_tab().is_some())
        })
    }

    /// The tab core last saved ([`WolfCore::saved_tab`]); an empty tab with none, or once shut
    /// down.
    #[must_use]
    pub fn saved_tab(&self) -> FfiAppTab {
        guarded(Some(self), FfiAppTab::empty(), || {
            self.core
                .borrow()
                .as_ref()
                .and_then(|core| core.saved_tab())
                .map_or_else(FfiAppTab::empty, FfiAppTab::from_tab)
        })
    }

    /// Focuses a specific Neovim window (click-to-focus, or after resolving a
    /// focus-direction intent into a concrete neighbour). A no-op once the core
    /// has been shut down.
    pub fn focus_win(&self, win: i64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.focus_win(win);
            }
        })
    }

    /// The captive nvim's liveness (`mod liveness`: `ALIVE` / `NOT_RESPONDING` /
    /// `DEAD`), a cheap lock-free read (no RPC). `DEAD` when the core is gone. The
    /// front-end reads this on each wake to drive the crash/stall overlay.
    #[must_use]
    pub fn liveness(&self) -> u8 {
        guarded(Some(self), liveness::DEAD, || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return liveness::DEAD;
            };
            // Map through `mod liveness` so a mismatch with `wolf_core::Liveness` fails to compile
            // rather than drifting silently.
            match core.liveness() {
                Liveness::Alive => liveness::ALIVE,
                Liveness::NotResponding => liveness::NOT_RESPONDING,
                Liveness::Dead => liveness::DEAD,
            }
        })
    }

    /// Restarts the captive nvim IN PLACE after a crash/stall (via
    /// [`WolfCore::restart_nvim`]). Returns `true` ONLY when an ACTUAL restart
    /// happened and succeeded (post-contract: liveness `Alive`, empty buffer
    /// list); `false` for a NO-OP (`Ok(false)` — a live nvim left
    /// undisturbed, or a concurrent restart in flight), when the respawn FAILED
    /// (logged; liveness is left `Dead`), or when the core is gone.
    ///
    /// Core reopens the open files itself, in the directory Neovim had moved to. On `false` the
    /// front-end re-reads [`liveness`](Self::liveness) and refreshes its overlay instead.
    #[must_use]
    pub fn restart(&self) -> bool {
        guarded(Some(self), false, || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return false;
            };
            match core.restart_nvim() {
                Ok(did_restart) => did_restart,
                Err(e) => {
                    tracing::warn!("wolf-ffi: nvim restart failed: {e}");
                    false
                }
            }
        })
    }

    /// Whether core restarts the dead nvim by itself, through
    /// [`WolfCore::may_auto_restart`]: one answer per death, and `false` unless liveness is
    /// `DEAD` or when the core is gone. The front-end asks it before it schedules an automatic
    /// [`restart`](Self::restart), and never before the user's.
    #[must_use]
    pub fn may_auto_restart(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.may_auto_restart())
        })
    }

    /// Forwards the focus of the tab this core serves to the captive Neovim UI via
    /// [`WolfCore::set_ui_focus`]: `true` when the tab gains focus, the app becoming
    /// active included (fires `FocusGained`, which the init.lua `WolfAutoRead`
    /// augroup rides to `:checktime` and reload an unmodified buffer changed on
    /// disk), `false` when it loses it. nvim fires the autocmd on every call, so
    /// the front-end sends each edge once. A no-op once the core has been shut down.
    pub fn set_ui_focus(&self, gained: bool) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.set_ui_focus(gained);
            }
        })
    }

    /// Shuts down the captive Neovim and tears down the runtime, or, for a handle attached to a
    /// session server ([`detaches`](Self::detaches)), detaches from the session, which goes on.
    ///
    /// Takes the core out of the handle (so a second call is a no-op) and consumes
    /// it via [`WolfCore::shutdown`]; any shutdown error is logged, not returned
    /// (the bridge signature is infallible). Neovim quits with `qa!`, which discards
    /// every unsaved buffer and deletes its swap file.
    pub fn shutdown(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow_mut().take() {
                if core.detaches() {
                    core.detach();
                } else if let Err(e) = core.shutdown() {
                    tracing::warn!("wolf-ffi: core shutdown failed: {e}");
                }
            }
        })
    }

    /// Shuts down like [`shutdown`](Self::shutdown), but force-kills the captive Neovim
    /// through [`WolfCore::kill`], so the swap files of its unsaved buffers survive. A handle
    /// attached to a session server detaches, as its `shutdown` does.
    ///
    /// Takes the core out of the handle, so a second call, or a later `shutdown`, is a
    /// no-op. It is for a close the tab's Neovim did not check.
    pub fn kill(&self) {
        guarded(Some(self), (), || {
            let taken = self.core.borrow_mut().take();
            match taken {
                Some(core) if core.detaches() => core.detach(),
                Some(core) => core.kill(),
                None => {}
            }
        })
    }

    /// Takes this handle's core out after a panic in one of its calls, kills it as
    /// [`kill`](Self::kill) does, and fires its wake, so the front-end reads `DEAD` at once. A
    /// handle attached to a session server detaches instead and reads its connection lost, so its
    /// tab reconnects to the session, which goes on.
    pub(crate) fn mark_dead(&self) {
        let taken = self
            .core
            .try_borrow_mut()
            .ok()
            .and_then(|mut core| core.take());
        if let Some(core) = taken {
            let detached = core.detaches();
            if detached {
                self.lost.set(true);
            }
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if detached {
                    core.detach();
                } else {
                    core.kill();
                }
            }));
            if ended.is_err() {
                tracing::error!(
                    "wolf-ffi: killing core {} after a panic panicked",
                    self.wake_token
                );
            }
        }
        registered_wake(self.wake_token)();
    }

    /// Whether the handle is attached to a session server's session, by
    /// [`wolf_ffi_attach`](crate::wolf_ffi_attach), so its [`shutdown`](Self::shutdown),
    /// [`kill`](Self::kill) and a caught panic detach it and the session goes on. `false` once
    /// shut down.
    #[must_use]
    pub fn detaches(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(HandleCore::detaches)
        })
    }

    /// The ID of the session the handle attached to, lowercase; `""` for a handle that did not
    /// attach to one.
    #[must_use]
    pub fn session_id(&self) -> String {
        guarded(Some(self), String::new(), || {
            self.session.map(|id| id.to_string()).unwrap_or_default()
        })
    }

    /// The machine of the session the handle attached to, by the name given to `ssh`; `""` for
    /// this machine and for a handle that did not attach to one.
    #[must_use]
    pub fn machine(&self) -> String {
        guarded(Some(self), String::new(), || {
            self.machine.clone().unwrap_or_default()
        })
    }

    /// The directory of the session the handle attached to, as its server's answer to the hello
    /// named it, canonical; `""` for a handle that did not attach to one.
    #[must_use]
    pub fn session_dir(&self) -> String {
        guarded(Some(self), String::new(), || self.session_dir.clone())
    }

    /// Whether the session ended, by an end from this client or another, a kill or a quit in its
    /// Neovim: the server sent `ended`. The front-end closes the tab unasked. `false` for a core in
    /// process and once shut down.
    #[must_use]
    pub fn session_ended(&self) -> bool {
        guarded(Some(self), false, || match self.core.borrow().as_ref() {
            Some(HandleCore::Session { client, .. }) => client.ended(),
            _ => false,
        })
    }

    /// Whether the connection to the session's server was lost while the session had not ended,
    /// as when the server crashed, or a caught panic detached the handle. The front-end
    /// reconnects. `false` for a core in process and once shut down otherwise.
    #[must_use]
    pub fn connection_lost(&self) -> bool {
        guarded(Some(self), false, || {
            if self.lost.get() {
                return true;
            }
            match self.core.borrow().as_ref() {
                Some(HandleCore::Session { client, .. }) => !client.connected() && !client.ended(),
                _ => false,
            }
        })
    }

    /// Whether the handle's client drives its session (`specs/sessions.md#the-driver`). `true` for
    /// a core in process, for a client no other has taken the driver from, and once shut down.
    #[must_use]
    pub fn is_driver(&self) -> bool {
        guarded(Some(self), true, || match self.core.borrow().as_ref() {
            Some(HandleCore::Session { client, .. }) => client.is_driver(),
            _ => true,
        })
    }

    /// Makes the handle's client its session's driver once the server takes it, which fires a
    /// wake. A no-op for a core in process and once shut down.
    pub fn take_driver(&self) {
        guarded(Some(self), (), || {
            if let Some(HandleCore::Session { client, .. }) = self.core.borrow().as_ref() {
                client.take_driver();
            }
        })
    }

    /// Ends the session through the handle's own connection: the server refuses, unless
    /// `force`, a Neovim waiting on the user, an unsaved buffer and a running program, and
    /// answers this client alone; an end reaches every client as ended
    /// (`specs/application-state.md#ending-a-session`). The default reply, not ended with no
    /// reason, for a core in process, once shut down, and when no answer came, logged.
    #[must_use]
    pub fn end_session(&self, force: bool) -> FfiEndReply {
        guarded(Some(self), FfiEndReply::default(), || {
            let core = self.core.borrow();
            let Some(HandleCore::Session { client, .. }) = core.as_ref() else {
                return FfiEndReply::default();
            };
            match client.end(force) {
                Ok(reply) => FfiEndReply::from(reply),
                Err(e) => {
                    tracing::warn!("wolf-ffi: ending the session got no answer: {e}");
                    FfiEndReply::default()
                }
            }
        })
    }

    /// An ender of the attached session, which may end it from any thread; the default, which
    /// answers the default end reply, for a handle that is not on a server.
    #[must_use]
    pub fn session_ender(&self) -> FfiSessionEnder {
        guarded(Some(self), FfiSessionEnder::default(), || {
            let core = self.core.borrow();
            let ender = match core.as_ref() {
                Some(HandleCore::Session { client, .. }) => Some(client.ender()),
                _ => None,
            };
            FfiSessionEnder { ender }
        })
    }

    /// Starts a streaming file-search session over the core's cwd, fed by the
    /// registered file-search wake.
    ///
    /// Infallible across the bridge: when the core has already been shut down it returns an
    /// empty-backed [`FfiFileSearch`] (whose [`FfiFileSearch::ranked`] yields no entries),
    /// mirroring
    /// [`read_frame`](WolfCoreHandle::read_frame)'s empty-frame fallback.
    #[must_use]
    pub fn start_file_search(&self) -> FfiFileSearch {
        guarded(Some(self), FfiFileSearch::empty(), || {
            let search =
                self.core.borrow().as_ref().map(|core| {
                    core.start_file_search(registered_filesearch_wake(self.wake_token))
                });
            FfiFileSearch { search }
        })
    }

    /// Starts a SEPARATE long-lived streaming file-search session for the
    /// file-tree sidebar, fed by the registered tree wake.
    ///
    /// Infallible across the bridge, exactly like
    /// [`start_file_search`](WolfCoreHandle::start_file_search): when the core has
    /// already been shut down it returns an empty-backed [`FfiFileSearch`] (whose projection
    /// methods yield nothing). The sidebar owns this session
    /// for its whole lifetime, independent of the transient picker session.
    #[must_use]
    pub fn start_tree_search(&self) -> FfiFileSearch {
        guarded(Some(self), FfiFileSearch::empty(), || {
            let search = self
                .core
                .borrow()
                .as_ref()
                .map(|core| core.start_file_search(registered_tree_wake(self.wake_token)));
            FfiFileSearch { search }
        })
    }

    /// Starts a ripgrep-backed CONTENT search for the sidebar search panel, fed by
    /// the registered search wake.
    ///
    /// Infallible across the bridge, exactly like
    /// [`start_file_search`](WolfCoreHandle::start_file_search): when the core has
    /// already been shut down (or `WOLF_RG_BIN` is unset) it returns an empty-backed
    /// [`FfiSearch`] (whose [`FfiSearch::projection`] is empty).
    /// Dropping the returned handle cancels the rg subprocess.
    #[must_use]
    pub fn start_search(
        &self,
        query: String,
        use_regex: bool,
        case_sensitive: bool,
        all_files: bool,
    ) -> FfiSearch {
        guarded(Some(self), FfiSearch { search: None }, || {
            let opts = SearchOptions {
                query,
                use_regex,
                case_sensitive,
                all_files,
            };
            let search = self
                .core
                .borrow()
                .as_ref()
                .map(|core| core.start_search(opts, registered_search_wake(self.wake_token)));
            FfiSearch { search }
        })
    }

    /// The captive nvim's `ignorecase` option (a one-shot seed for the search
    /// panel's "case sensitive" toggle). Blocks briefly on the captive nvim; false
    /// on error/timeout or a shut-down core.
    #[must_use]
    pub fn ignorecase(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.ignorecase())
        })
    }

    /// Opens `path` AND jumps the cursor to `line`/`col` (a search-result click)
    /// via [`InputEvent::OpenAt`]; the core's input pump records the MRU. `line` is
    /// 1-based, `col` a 0-based byte offset. A no-op once the core has been shut
    /// down.
    pub fn open_at(&self, path: String, line: u64, col: u64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.open_at(PathBuf::from(path), line, col);
            }
        })
    }

    /// Builds a fresh command-palette session seeded with every machine's recent
    /// folders, as [`wolf_ffi_recent_folders`](crate::wolf_ffi_recent_folders) lists them
    /// for File > Open Recent, + the global command MRU.
    ///
    /// The front-end feeds each OTHER open window via
    /// [`FfiCommandPalette::add_window`], then filters per keystroke via
    /// [`FfiCommandPalette::ranked`]. Infallible across the bridge: when the core
    /// has already been shut down it returns an empty-backed session (no recent
    /// folders and a disabled MRU), mirroring
    /// [`start_file_search`](WolfCoreHandle::start_file_search)'s empty-frame
    /// fallback.
    #[must_use]
    pub fn command_palette(&self) -> FfiCommandPalette {
        guarded(Some(self), FfiCommandPalette::empty(), || {
            let borrow = self.core.borrow();
            let (recent_dirs, command_mru) = borrow.as_ref().map_or_else(
                || (Vec::new(), CommandMru::disabled()),
                |core| (crate::shared_recent_dirs().folders(), core.command_mru()),
            );
            FfiCommandPalette {
                recent_dirs,
                windows: RefCell::new(Vec::new()),
                command_mru,
            }
        })
    }

    /// The absolute path of the buffer currently being edited (canonicalized by
    /// core via the `wolf_current_file` notification), or the empty string for an
    /// unnamed buffer or a shut-down core.
    ///
    /// Read on each editor wake by the sidebar to highlight + reveal the current
    /// file.
    #[must_use]
    pub fn current_file(&self) -> String {
        guarded(Some(self), String::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return String::new();
            };
            let snapshot = core.read_snapshot();
            snapshot
                .current_file
                .as_ref()
                .map_or_else(String::new, |p| p.to_string_lossy().into_owned())
        })
    }

    /// Neovim's LIVE, already-canonicalized working directory (tracking
    /// `:cd`/`DirChanged`), or the empty string until nvim first reports it or
    /// after the core has been shut down.
    ///
    /// Read on each editor render wake by the sidebar to re-root the file tree
    /// when the cwd changed. Routes through [`WolfCore::live_cwd`] — cwd is NOT in
    /// the render snapshot, so (unlike [`current_file`](Self::current_file)) it
    /// must not read `read_snapshot()`.
    #[must_use]
    pub fn cwd(&self) -> String {
        guarded(Some(self), String::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return String::new();
            };
            core.live_cwd()
                .map_or_else(String::new, |p| p.to_string_lossy().into_owned())
        })
    }

    /// [`WolfCore::recent_dirs`], each `PathBuf` mapped via
    /// `to_string_lossy().into_owned()`; an empty `Vec` once the core has been shut
    /// down.
    #[must_use]
    pub fn recent_dirs(&self) -> Vec<String> {
        guarded(Some(self), Vec::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return Vec::new();
            };
            core.recent_dirs()
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect()
        })
    }

    /// [`WolfCore::record_recent_dir`] of `path`; a no-op once the core has been
    /// shut down. A handle on another machine records `path` on that machine, as given, through
    /// [`wolf_core::RecentDirs::record_remote`].
    ///
    /// Called by the macOS shell once per Open Folder, on the core of the tab that
    /// ends on the folder.
    pub fn record_recent_dir(&self, path: String) {
        guarded(Some(self), (), || {
            if let Some(machine) = &self.machine {
                crate::shared_recent_dirs().record_remote(machine, &path);
                return;
            }
            if let Some(core) = self.core.borrow().as_ref() {
                core.record_recent_dir(std::path::Path::new(&path));
            }
        })
    }

    /// The `WolfTitlebar` theme group's background color, from
    /// `Snapshot.theme.titlebar.bg`.
    ///
    /// Follows the `default_fg`/`default_bg` unset convention: `set == false`
    /// when the group is absent or cleared, or once the core has been shut
    /// down. Read on each render wake by the macOS shell, which prefers it to
    /// the `Normal` background for the titlebar's `NSWindow.backgroundColor`.
    #[must_use]
    pub fn theme_titlebar_bg(&self) -> FfiColor {
        guarded(Some(self), FfiColor::unset(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiColor::unset();
            };
            FfiColor::from_opt(core.read_snapshot().theme.titlebar.bg)
        })
    }

    /// The `WolfTitlebar` theme group's foreground color, carried across the
    /// bridge and applied by no front-end: the macOS title follows the resolved
    /// appearance.
    ///
    /// Same unset convention as [`theme_titlebar_bg`](Self::theme_titlebar_bg).
    #[must_use]
    pub fn theme_titlebar_fg(&self) -> FfiColor {
        guarded(Some(self), FfiColor::unset(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiColor::unset();
            };
            FfiColor::from_opt(core.read_snapshot().theme.titlebar.fg)
        })
    }

    /// The per-pane statusbar strings for the window drawing into `grid`.
    ///
    /// Delegates to [`wolf_core::WolfCore::pane_status`], which joins `grid` →
    /// window → buffer path and formats it over nvim's live cwd + the user's
    /// home. Returns the `[No Name]` filename with an empty display path when the
    /// core is gone (mirroring the empty-status convention for unnamed buffers).
    #[must_use]
    pub fn pane_status_for_grid(&self, grid: u64) -> FfiPaneStatus {
        guarded(Some(self), FfiPaneStatus::empty(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiPaneStatus::empty();
            };
            FfiPaneStatus::from_pane_status(core.pane_status(grid))
        })
    }

    /// What window `win` shows, read from core's `win_buffers` map by handle.
    ///
    /// Any window reports its own buffer, whether or not it is the active one. The path
    /// is the same string `pane_status_for_grid(..).abs_path()` gives the window. Not
    /// reported, with an empty path, for an unknown window or a shut-down core.
    #[must_use]
    pub fn win_buffer(&self, win: i64) -> FfiWinBuffer {
        guarded(Some(self), FfiWinBuffer::unreported(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiWinBuffer::unreported();
            };
            let snap = core.read_snapshot();
            snap.win_buffers
                .get(&win)
                .map_or_else(FfiWinBuffer::unreported, |wb| FfiWinBuffer {
                    reported: true,
                    abs_path: wb
                        .path
                        .as_ref()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    terminal: wb.terminal.map_or(0, |id| id.0),
                })
        })
    }

    /// Window `win`'s cursor and top line, read from the snapshot through
    /// [`WolfCore::window_cursor`] for the application state's capture.
    ///
    /// Never blocks, and lags Neovim by a flush. Not found, with every field `0`, for
    /// `win <= 0`, a window the snapshot does not hold, or a shut-down core.
    #[must_use]
    pub fn window_cursor(&self, win: i64) -> FfiWindowCursor {
        guarded(Some(self), FfiWindowCursor::default(), || {
            self.core
                .borrow()
                .as_ref()
                .and_then(|core| core.window_cursor(win))
                .map_or_else(FfiWindowCursor::default, |c| FfiWindowCursor {
                    found: true,
                    line: c.cursor.line,
                    col: c.cursor.col,
                    top_line: c.top_line,
                })
        })
    }

    /// Asks the tab's Neovim whether Close Tab may close it, through
    /// [`WolfCore::request_close_tab`], answering with `mod close_tab_answer`.
    ///
    /// Blocks up to the core's RPC timeout, but answers `WAITING` at once, unasked, while
    /// Neovim waits on the user. `CLOSING` means the tab closes on its drained `close_tab`;
    /// `NO_ANSWER`, which a shut-down core also gives, means the caller closes the tab
    /// unchecked.
    #[must_use]
    pub fn request_close_tab(&self) -> u8 {
        guarded(Some(self), close_tab_answer::NO_ANSWER, || {
            let answer = self
                .core
                .borrow()
                .as_ref()
                .map(|core| core.request_close_tab());
            match answer {
                None | Some(CloseTabAnswer::NoAnswer) => close_tab_answer::NO_ANSWER,
                Some(CloseTabAnswer::Refused) => close_tab_answer::REFUSED,
                Some(CloseTabAnswer::Closing) => close_tab_answer::CLOSING,
                Some(CloseTabAnswer::Waiting) => close_tab_answer::WAITING,
            }
        })
    }

    /// Asks the tab's Neovim whether it holds a modified buffer, silently, through
    /// [`WolfCore::request_unsaved`], answering with `mod unsaved_answer`.
    ///
    /// Blocks up to the core's RPC timeout, but answers `WAITING` at once, unasked, while
    /// Neovim waits on the user. `NO_ANSWER`, which a shut-down core also gives, is counted
    /// as clean by the caller.
    #[must_use]
    pub fn request_unsaved(&self) -> u8 {
        guarded(Some(self), unsaved_answer::NO_ANSWER, || {
            let answer = self
                .core
                .borrow()
                .as_ref()
                .map(|core| core.request_unsaved());
            match answer {
                None | Some(UnsavedAnswer::NoAnswer) => unsaved_answer::NO_ANSWER,
                Some(UnsavedAnswer::Unsaved) => unsaved_answer::UNSAVED,
                Some(UnsavedAnswer::Clean) => unsaved_answer::CLEAN,
                Some(UnsavedAnswer::Waiting) => unsaved_answer::WAITING,
            }
        })
    }

    /// Echoes E37 or E162 for the tab's first modified buffer, through
    /// [`WolfCore::show_unsaved`]: `true` when it echoed, and `false` when nothing is
    /// unsaved, on an error or once the core has been shut down.
    pub fn show_unsaved(&self) -> bool {
        guarded(Some(self), false, || {
            let shown = self.core.borrow().as_ref().map(|core| core.show_unsaved());
            shown.unwrap_or(false)
        })
    }

    /// Opens `path` (an absolute filesystem path) in Neovim via
    /// [`InputEvent::Open`]; the core's input pump records the MRU. A no-op once
    /// the core has been shut down.
    pub fn open(&self, path: String) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.send_input(InputEvent::Open {
                    path: PathBuf::from(path),
                });
            }
        })
    }

    /// Shows `message` in the message toast as an error through
    /// [`WolfCore::echo_error`], keeping it in `:messages`. A no-op once the core has
    /// been shut down.
    pub fn echo_error(&self, message: String) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.echo_error(&message);
            }
        })
    }

    /// Changes the tab's working directory to `path` (an absolute filesystem path)
    /// via [`InputEvent::Chdir`] (`:tcd`, the tab-local cwd). A no-op once the core
    /// has been shut down.
    pub fn chdir(&self, path: String) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.send_input(InputEvent::Chdir {
                    path: PathBuf::from(path),
                });
            }
        })
    }

    /// Sets the global `background` option via [`WolfCore::set_background`]
    /// (`:set background=dark|light`). `dark: true` selects dark, `false` light.
    /// The macOS front-end pushes the resolved appearance at launch and, in
    /// `auto` mode, live when the OS toggles. A no-op once the core has been shut
    /// down.
    pub fn set_background(&self, dark: bool) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.set_background(dark);
            }
        })
    }

    /// Close Pane: closes the current split (the pane) via [`InputEvent::ClosePane`]. On the
    /// tab's last pane, the drawer not counting, it takes `:q`'s path, which refuses unsaved
    /// changes or notifies `close_tab`. A no-op once the core has been shut down.
    pub fn close_pane(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.send_input(InputEvent::ClosePane);
            }
        })
    }

    /// Splits the active pane into two stacked panes, as `:split`, via
    /// [`WolfCore::split_pane`]. A no-op once the core has been shut down.
    pub fn split_horizontal(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.split_pane(SplitOrientation::Horizontal);
            }
        })
    }

    /// Splits the active pane into two side-by-side panes, as `:vsplit`, via
    /// [`WolfCore::split_pane`]. A no-op once the core has been shut down.
    pub fn split_vertical(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.split_pane(SplitOrientation::Vertical);
            }
        })
    }

    /// Opens a new empty buffer in the current window and names it the next free
    /// `Untitled N.md` — `Untitled.md`, then `Untitled 2.md`, … (the first name
    /// colliding with neither an existing buffer nor a file on disk in cwd),
    /// markdown-typed but NOT written to disk — via [`InputEvent::NewBuffer`]
    /// (the `wolf_new_untitled` Lua helper). A no-op once the core has been shut
    /// down.
    pub fn new_buffer(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.send_input(InputEvent::NewBuffer);
            }
        })
    }

    /// Toggles the terminal drawer via [`WolfCore::toggle_terminal`], which
    /// starts the drawer's session when none is live. A no-op once the core is gone.
    pub fn toggle_terminal(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.toggle_terminal();
            }
        })
    }

    /// Toggles the active buffer's content width between the default column cap,
    /// `PaneContainerView.maxGridCols`, and full pane width via
    /// [`WolfCore::toggle_full_width`] (the `wolf_toggle_full_width` Lua helper; targets
    /// the SOURCE buffer when the active pane is a preview scratch). A no-op once the
    /// core is gone.
    pub fn toggle_full_width(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.toggle_full_width();
            }
        })
    }

    /// Whether the active buffer is in FULL-WIDTH mode (`current_is_full_width`).
    /// Drives the View > Use full width for content menu checkmark. False once the
    /// core has been shut down.
    #[must_use]
    pub fn is_full_width_active(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.is_full_width_active())
        })
    }

    /// Toggle Edit in Place, through [`WolfCore::toggle_edit_in_place`]: core flips the active
    /// edit pane's mode, or the edit-in-place setting with a toast of what it became. A no-op
    /// once the core has been shut down.
    pub fn toggle_edit_in_place(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.toggle_edit_in_place();
            }
        })
    }

    /// Whether Toggle Edit in Place's menu item is checked, through
    /// [`WolfCore::is_edit_in_place_active`]: the active edit pane's mode, else the edit-in-place
    /// setting. False once the core has been shut down.
    #[must_use]
    pub fn is_edit_in_place_active(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.is_edit_in_place_active())
        })
    }

    /// Whether the window `win` is in FULL-WIDTH mode (the per-window `full_width`
    /// map). The front-end threads this into a pane's geometry (`maxCols: nil` for
    /// full width, `PaneContainerView.maxGridCols` otherwise). False once the core has
    /// been shut down or when `win` is absent from the map.
    #[must_use]
    pub fn full_width_for_win(&self, win: i64) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|c| c.full_width_for_win(win))
        })
    }

    /// The current visual-mode selection yanked to text, or the empty string
    /// when not in visual mode / the selection is empty / the core is gone.
    /// Blocks briefly on the captive nvim (see
    /// [`WolfCore::copy_visual_selection`]).
    #[must_use]
    pub fn copy_selection(&self) -> String {
        guarded(Some(self), String::new(), || {
            self.core
                .borrow()
                .as_ref()
                .and_then(|core| core.copy_visual_selection())
                .unwrap_or_default()
        })
    }

    /// Pastes `text` into the active document via [`InputEvent::Paste`]
    /// (`nvim_paste`). A no-op once the core has been shut down.
    pub fn paste(&self, text: String) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.paste(text);
            }
        })
    }

    /// Builds a fresh buffer-picker session seeded from a blocking snapshot of the
    /// core's listed buffers plus the live cwd.
    ///
    /// The front-end filters per keystroke via [`FfiBufferPicker::ranked`].
    /// Infallible across the bridge: when the core has already been shut down it
    /// returns an empty-backed session (no buffers, no cwd), mirroring
    /// [`command_palette`](WolfCoreHandle::command_palette)'s empty fallback.
    #[must_use]
    pub fn buffer_picker(&self) -> FfiBufferPicker {
        guarded(Some(self), FfiBufferPicker::empty(), || {
            let borrow = self.core.borrow();
            let (buffers, cwd) = borrow.as_ref().map_or_else(
                || (Vec::new(), None),
                |core| (core.list_buffers(), core.live_cwd()),
            );
            FfiBufferPicker { buffers, cwd }
        })
    }

    /// Switches the ACTIVE window to buffer `bufnr` via [`InputEvent::SwitchBuffer`]
    /// (window-scoped `nvim_win_set_buf` + per-pane view restore).
    ///
    /// Resolves the active window live from the snapshot; a no-op when the core is
    /// gone or no active window is known (handle 0).
    pub fn switch_buffer(&self, bufnr: i64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                let win = core.read_snapshot().active_win.unwrap_or(0);
                if win != 0 {
                    core.switch_buffer(win, bufnr);
                }
            }
        })
    }

    /// Whether the active document is in Neovim visual mode. Gates the Edit >
    /// Copy menu item. False once the core has been shut down.
    #[must_use]
    pub fn is_visual_mode(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|c| c.read_snapshot().is_visual_mode())
        })
    }

    /// Whether the active buffer is a Markdown file. Gates the View > Preview menu
    /// item + palette row. False once the core has been shut down.
    #[must_use]
    pub fn is_markdown_active(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|c| c.read_snapshot().is_markdown_active())
        })
    }

    /// Whether the active buffer is a PREVIEW buffer (`current_is_preview`). Gates
    /// the View > Edit menu item. False once the core has been shut down.
    #[must_use]
    pub fn is_preview_active(&self) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|c| c.read_snapshot().is_preview_active())
        })
    }

    /// Navigates from the active PREVIEW pane back to its source file in place —
    /// the active pane becomes an edit pane — and returns the source buffer's
    /// number.
    ///
    /// Blocks briefly on the captive nvim. Returns `0` when the active buffer is
    /// not a preview, on error, or once the core has been shut down.
    #[must_use]
    pub fn edit_source(&self) -> i64 {
        guarded(Some(self), 0, || {
            self.core
                .borrow()
                .as_ref()
                .map_or(0, |core| core.edit_source())
        })
    }

    /// Previews the active source buffer in place — the active pane becomes the
    /// preview pane — and returns the preview scratch buffer's number.
    ///
    /// Blocks briefly on the captive nvim. Returns `0` when the active buffer is
    /// not Markdown, on error, or once the core has been shut down.
    #[must_use]
    pub fn open_preview(&self) -> i64 {
        guarded(Some(self), 0, || {
            self.core
                .borrow()
                .as_ref()
                .map_or(0, |core| core.open_preview())
        })
    }

    /// The body core last pushed for Markdown buffer `source_bufnr`, whole
    /// ([`wolf_core::WolfCore::preview_body`]): its HTML and its page, both from this one read.
    ///
    /// A snapshot read, with no RPC. Holds no body before core pushed one, once no page shows the
    /// source, or once the core has been shut down.
    #[must_use]
    pub fn pushed_body(&self, source_bufnr: i64) -> FfiPushedBody {
        guarded(Some(self), FfiPushedBody::default(), || FfiPushedBody {
            body: self
                .core
                .borrow()
                .as_ref()
                .and_then(|c| c.preview_body(source_bufnr)),
        })
    }

    /// The colour custom properties of a preview page's root style, as
    /// [`wolf_core::markdown::preview_colour_properties`] writes the snapshot's
    /// [`wolf_core::Snapshot::preview_colours`]; empty until Neovim has reported them, and once
    /// the core is shut down.
    #[must_use]
    pub fn preview_colour_properties(&self) -> String {
        guarded(Some(self), String::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return String::new();
            };
            let colours = core.read_snapshot().preview_colours();
            colours.map_or_else(String::new, |colours| preview_colour_properties(&colours))
        })
    }

    /// The image `uri`, a `wolf-preview:` URI preview window `win` asked for, under core's guard
    /// ([`wolf_core::WolfCore::preview_asset`]).
    ///
    /// Runs on the caller's thread: a read of the file, or through a session client a request to
    /// its server. Not found on a refusal and once the core has been shut down.
    #[must_use]
    pub fn preview_asset(&self, win: i64, uri: String) -> FfiPreviewAsset {
        guarded(Some(self), FfiPreviewAsset::default(), || {
            FfiPreviewAsset::from_asset(
                self.core
                    .borrow()
                    .as_ref()
                    .and_then(|c| c.preview_asset(win, &uri)),
            )
        })
    }

    /// Repoints the preview window `win` at the Markdown file at absolute `path`
    /// (a linked file the user clicked in the preview), replacing that pane's preview
    /// with the linked file's, and returns the linked file's SOURCE bufnr.
    ///
    /// Blocks briefly on the captive nvim. Returns the linked file's source bufnr
    /// (`> 0`) on success; `0` when `path` is empty, unreadable, or not Markdown, on
    /// error, or once the core has been shut down. `path` is ABSOLUTE (no relative
    /// resolution). On `0` the front-end falls back to a plain open.
    #[must_use]
    pub fn preview_file(&self, win: i64, path: String) -> i64 {
        guarded(Some(self), 0, || {
            self.core
                .borrow()
                .as_ref()
                .map_or(0, |c| c.preview_file(win, &path))
        })
    }

    /// Previews the already-open buffer `bufnr` in window `win` (`0` = the current
    /// window), replacing that pane's buffer with the source's preview scratch —
    /// the preview-mode buffer-picker activation path.
    ///
    /// Blocks briefly on the captive nvim. Returns the source bufnr (`> 0`) on
    /// success; `0` when `bufnr` is invalid, unnamed, or not Markdown, on error, or
    /// once the core has been shut down. On `0` the front-end falls back to
    /// [`switch_buffer`](Self::switch_buffer) (the pane converts to edit mode).
    #[must_use]
    pub fn preview_buffer(&self, win: i64, bufnr: i64) -> i64 {
        guarded(Some(self), 0, || {
            self.core
                .borrow()
                .as_ref()
                .map_or(0, |c| c.preview_buffer(win, bufnr))
        })
    }

    /// Previews the active pane's Markdown file in ANOTHER pane: binds the
    /// preview scratch into `target_win` when it is a usable other pane, else
    /// splits a new pane to the right (surfacing as an ordinary vertical Split
    /// layout intent). Focus stays in the source-editing pane.
    ///
    /// Blocks briefly on the captive nvim. Returns the SOURCE bufnr (`> 0`) on
    /// success; `0` when the active buffer is not Markdown, on error, or once
    /// the core has been shut down.
    #[must_use]
    pub fn preview_in_other(&self, target_win: i64) -> i64 {
        guarded(Some(self), 0, || {
            self.core
                .borrow()
                .as_ref()
                .map_or(0, |c| c.preview_in_other(target_win))
        })
    }

    /// Edits the active preview pane's SOURCE file in ANOTHER pane: binds the
    /// source into `target_win` when it is a usable other pane, else splits (the
    /// scratch keeps the new right window, the source lands in the original).
    /// Focuses the pane now editing the source.
    ///
    /// Blocks briefly on the captive nvim. Returns the bufnr bound into that
    /// pane (`> 0`) on success; `0` when the active pane is not a preview, on
    /// error, or once the core has been shut down.
    #[must_use]
    pub fn edit_in_other(&self, target_win: i64) -> i64 {
        guarded(Some(self), 0, || {
            self.core
                .borrow()
                .as_ref()
                .map_or(0, |c| c.edit_in_other(target_win))
        })
    }

    /// Gives the core the [`TabId`] `saved` names when that parses, else a fresh one, for its
    /// saved tab, and returns it lowercase. `""` once shut down.
    ///
    /// The core posts its tab under that ID to the shared app-state store, when a state dir
    /// resolved, through [`WolfCore::save_tab_to`]. A handle attached to a session server first
    /// makes the tab name the server's session there, whose row and project state the server
    /// writes ([`wolf_core::AppStateStore::serve_tab`]), naming its machine when it is another
    /// ([`wolf_core::AppStateStore::serve_remote_tab`]). Any other core, served inside the app or
    /// in process, gets the session its tab is saved under,
    /// [`wolf_core::AppStateStore::session_of`], else a fresh one, as the ID its terminals carry in
    /// `WOLF_SESSION_ID` ([`wolf_core::CoreApi::set_session_id`]); an attached core's terminals
    /// carry its server's.
    #[must_use]
    pub fn assign_tab_id(&self, saved: String) -> String {
        guarded(Some(self), String::new(), || {
            let core = self.core.borrow();
            let Some(core) = core.as_ref() else {
                return String::new();
            };
            let id = TabId::parse(&saved).unwrap_or_else(TabId::random);
            let store = crate::shared_app_state();
            if let Some(store) = &store {
                if let Some(session) = self.session.filter(|_| core.detaches()) {
                    match &self.machine {
                        Some(machine) => store.serve_remote_tab(id, session, machine),
                        None => store.serve_tab(id, session),
                    }
                }
            }
            let session = store
                .as_ref()
                .map_or_else(SessionId::random, |store| store.session_of(id));
            core.set_session_id(session);
            if let Some(store) = store {
                core.save_tab_to(store, id);
            }
            id.to_string()
        })
    }

    /// The ID this handle's terminals carry in `WOLF_SESSION_ID`, lowercase: an attached
    /// handle's session, or the one [`assign_tab_id`](Self::assign_tab_id) gave any other.
    /// `""` before that and once shut down.
    #[must_use]
    pub fn terminal_session_id(&self) -> String {
        guarded(Some(self), String::new(), || {
            self.core
                .borrow()
                .as_ref()
                .and_then(|core| core.session_id())
                .map(|id| id.to_string())
                .unwrap_or_default()
        })
    }

    /// A snapshot of the open preview panes: one [`FfiPreview`] per window showing a
    /// preview scratch buffer, each joined to its source buffer's live
    /// `changedtick` (from `Snapshot::markdown_ticks`, `0` until the first
    /// `wolf_markdown_dirty`) AND to the editor CURSOR it follows (from
    /// `Snapshot::followed_cursor`, the `line: 0` "unknown" sentinel while no editor pane shows
    /// the source or before its first `wolf_markdown_cursor`) AND to the version of its pushed
    /// body (from `Snapshot::preview_bodies`, `0` until core pushes one). Every join keys on the
    /// same `PreviewInfo::source_bufnr`. Each also carries the scroll its pane's history recorded
    /// for it ([`WolfCore::history_preview_scroll`]). Empty once the core has been shut down.
    #[must_use]
    pub fn previews(&self) -> Vec<FfiPreview> {
        guarded(Some(self), Vec::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return Vec::new();
            };
            // The snapshot guard drops at the block's end, before the nav mutex is taken.
            let rows: Vec<(FfiPreview, PathBuf)> = {
                let snap = core.read_snapshot();
                snap.previews
                    .iter()
                    .map(|(&win, info)| {
                        let source_tick = snap
                            .markdown_ticks
                            .get(&info.source_bufnr)
                            .copied()
                            .unwrap_or(0);
                        let cursor = snap.followed_cursor(info.source_bufnr);
                        let body_version = snap
                            .preview_bodies
                            .get(&info.source_bufnr)
                            .map_or(0, |b| b.version);
                        let source_display_path =
                            core.display_path(&info.source_path.to_string_lossy());
                        let row = FfiPreview::from_preview(
                            win,
                            info,
                            source_tick,
                            body_version,
                            source_display_path,
                            cursor,
                        );
                        (row, info.source_path.clone())
                    })
                    .collect()
            };
            rows.into_iter()
                .map(|(mut row, source)| {
                    row.history_scroll = core.history_preview_scroll(row.win, &source);
                    row
                })
                .collect()
        })
    }

    /// A snapshot of the pages of edit panes that edit in place: one [`FfiInPlace`] per window
    /// of `Snapshot::in_place`, each joined to the version of its buffer's pushed body (from
    /// `Snapshot::preview_bodies`, `0` until core pushes one). A snapshot read with no Neovim
    /// call; empty once the core has been shut down.
    #[must_use]
    pub fn in_place(&self) -> Vec<FfiInPlace> {
        guarded(Some(self), Vec::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return Vec::new();
            };
            let snap = core.read_snapshot();
            snap.in_place
                .iter()
                .map(|(&win, info)| {
                    let body_version = snap
                        .preview_bodies
                        .get(&info.source_bufnr)
                        .map_or(0, |b| b.version);
                    FfiInPlace::from_in_place(win, info, body_version)
                })
                .collect()
        })
    }

    /// Window `win`'s frame ([`wolf_core::render::Snapshot::in_place_frame`]): the body it names,
    /// its presentation, which [`presentation::build`] makes with `focused` the focus of the
    /// window's pane, the string [`projection::search_paint`] answers for its page and the
    /// question [`raw_text::question`] answers it, all from one snapshot read, so the
    /// presentation's rows are the rows the frame describes and the body is the one whose unit
    /// tags its range names.
    ///
    /// A snapshot read with no Neovim call. Holds no frame while the window has none, and once the
    /// core has been shut down; the presentation is empty too while the window has no grid.
    #[must_use]
    pub fn in_place_frame(&self, win: i64, focused: bool) -> FfiInPlaceFrame {
        guarded(Some(self), FfiInPlaceFrame::default(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiInPlaceFrame::default();
            };
            let snap = core.read_snapshot();
            FfiInPlaceFrame {
                body: snap.in_place_frame(win).map(|(_, body)| body.clone()),
                presentation: presentation::build(&snap, win, focused).unwrap_or_default(),
                paint: projection::search_paint(&snap, win).unwrap_or_default(),
                question: raw_text::question(&snap, win).unwrap_or_default(),
            }
        })
    }

    /// Hands core `view`, what window `win`'s edit-in-place page answered to
    /// `window.__wolfInPlace.view()`, or its preview page to `window.__wolfPager.view()`, unread
    /// as [`InputEvent::PageView`], as specs/edit-in-place.md#the-slice and
    /// specs/preview-navigation.md#the-view say. A no-op once the core is shut down.
    pub fn page_view(&self, win: i64, view: String) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.send_input(InputEvent::PageView { win, view });
            }
        })
    }

    /// The presentation of preview window `win`'s pager, which [`pager::build`] makes from one
    /// snapshot read, for its page's `window.__wolfPager.present`, as
    /// specs/preview-navigation.md#the-cursor-and-the-page says.
    ///
    /// A snapshot read with no Neovim call. `""` while the window has no pager or shows no
    /// preview, while its source has no body, and once the core has been shut down.
    #[must_use]
    pub fn preview_pager(&self, win: i64) -> String {
        guarded(Some(self), String::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return String::new();
            };
            pager::build(&core.read_snapshot(), win).unwrap_or_default()
        })
    }

    /// The match string of preview window `win`, which [`projection::search_paint`] answers from
    /// one snapshot read, for its page's `window.__wolfPager.paint`, as
    /// specs/preview-navigation.md#a-previews-page says.
    ///
    /// A snapshot read with no Neovim call. `""` while core answers none for the window, and once
    /// the core has been shut down.
    #[must_use]
    pub fn preview_paint(&self, win: i64) -> String {
        guarded(Some(self), String::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return String::new();
            };
            projection::search_paint(&core.read_snapshot(), win).unwrap_or_default()
        })
    }

    /// The question core answers preview window `win`'s page about its raw-markup blocks, which
    /// [`raw_text::question`] answers from one snapshot read, for its page's
    /// `window.__wolfInPlace.read`, as specs/raw-markup-text.md#front-ends says.
    ///
    /// A snapshot read with no Neovim call. `""` while the window shows no body, and once the core
    /// has been shut down.
    #[must_use]
    pub fn raw_question(&self, win: i64) -> String {
        guarded(Some(self), String::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return String::new();
            };
            raw_text::question(&core.read_snapshot(), win).unwrap_or_default()
        })
    }

    /// Hands core `answer`, what window `win`'s page answered to `read(q, v)`, unread as
    /// [`InputEvent::RawText`], as specs/raw-markup-text.md#front-ends says. A no-op once the core
    /// is shut down.
    pub fn raw_text(&self, win: i64, answer: String) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.send_input(InputEvent::RawText { win, answer });
            }
        })
    }

    /// Hands core `hit`, what window `win`'s edit-in-place page answered to `hit(x, y)` at the
    /// pointer, unread with `ev` as [`InputEvent::PageMouse`], as specs/edit-in-place.md#clicks
    /// says. A no-op on an unrecognized button or action discriminant, or once the core is shut
    /// down.
    pub fn page_mouse(&self, win: i64, hit: String, ev: FfiPageMouse) {
        guarded(Some(self), (), || {
            if let Some(event) = page_mouse_from_ffi(win, hit, &ev) {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.send_input(event);
                }
            }
        })
    }

    /// Whether pane `win` has an older entry to go Back to in its per-pane
    /// navigation history.
    ///
    /// A cheap snapshot-side read (a brief mutex, no RPC), so the front-end can call
    /// it on every render wake to enable/disable the toolbar button. `false` for an
    /// unknown window, a never-navigated pane, the terminal DRAWER (which is EXCLUDED
    /// from history), or once the core has been shut down.
    #[must_use]
    pub fn history_can_back(&self, win: i64) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|c| c.history_can_back(win))
        })
    }

    /// Whether pane `win` has a newer entry to go Forward to. Same contract as
    /// [`history_can_back`](Self::history_can_back).
    #[must_use]
    pub fn history_can_forward(&self, win: i64) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|c| c.history_can_forward(win))
        })
    }

    /// Queues a move of pane `win` one entry BACK in its navigation history
    /// (fire-and-forget), through [`WolfCore::history_back`].
    ///
    /// The move is made at its turn behind input queued before it, and REVERTED when the
    /// recorded target no longer exists, so Back stays available. A no-op at the bottom of
    /// the stack, for an unknown window, or once the core has been shut down.
    pub fn history_back(&self, win: i64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.history_back(win);
            }
        })
    }

    /// Queues a move of pane `win` one entry FORWARD. Same contract as
    /// [`history_back`](Self::history_back).
    pub fn history_forward(&self, win: i64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.history_forward(win);
            }
        })
    }

    /// Queues a move of pane `win` to the STACK index `index` (an [`FfiHistoryEntry::index`]).
    ///
    /// A no-op for an out-of-range index AND for the cursor's own index, so clicking
    /// the checkmarked History-menu row does nothing. Otherwise identical to
    /// [`history_back`](Self::history_back).
    pub fn history_jump(&self, win: i64, index: u32) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.history_jump(win, index as usize);
            }
        })
    }

    /// Pane `win`'s History-menu rows as opaque [`FfiHistoryEntry`] values:
    /// NEWEST-FIRST, capped at 10 DISTINCT targets, carrying finished disambiguated
    /// labels and at most one `is_current`. Empty for an unknown window, a
    /// never-navigated pane, the terminal DRAWER, or once the core has been shut
    /// down.
    #[must_use]
    pub fn history_entries(&self, win: i64) -> Vec<FfiHistoryEntry> {
        guarded(Some(self), Vec::new(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return Vec::new();
            };
            core.history_entries(win)
                .into_iter()
                .map(FfiHistoryEntry::from_menu_row)
                .collect()
        })
    }

    /// The native command line (`ext_cmdline`) as an opaque [`FfiCmdline`].
    ///
    /// Projects [`Snapshot::cmdline`](wolf_core::Snapshot::cmdline). An inactive
    /// command line — or a shut-down core — yields the inactive default (the
    /// front-end paints nothing / falls back to the last toast line).
    #[must_use]
    pub fn cmdline(&self) -> FfiCmdline {
        guarded(Some(self), FfiCmdline::empty(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiCmdline::empty();
            };
            FfiCmdline::from_cmdline(&core.read_snapshot().cmdline)
        })
    }

    /// The completion popup (`ext_popupmenu`) as an opaque [`FfiPum`].
    ///
    /// Projects [`Snapshot::pum`](wolf_core::Snapshot::pum). A hidden popup — or
    /// a shut-down core — yields the hidden default.
    #[must_use]
    pub fn pum(&self) -> FfiPum {
        guarded(Some(self), FfiPum::empty(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiPum::empty();
            };
            FfiPum::from_pum(&core.read_snapshot().pum)
        })
    }

    /// The message toast (`ext_messages`) as an opaque [`FfiToast`].
    ///
    /// Projects [`Snapshot::toast`](wolf_core::Snapshot::toast), RESOLVING each
    /// chunk's colors and the toast's background in Rust through
    /// [`Snapshot::toast_style`](wolf_core::Snapshot::toast_style), over `NormalFloat`'s
    /// colours — message color is load-bearing and must never be re-resolved in Swift. An
    /// empty toast — or a shut-down core — yields the hidden default.
    #[must_use]
    pub fn toast(&self) -> FfiToast {
        guarded(Some(self), FfiToast::empty(), || {
            let borrow = self.core.borrow();
            let Some(core) = borrow.as_ref() else {
                return FfiToast::empty();
            };
            FfiToast::from_snapshot(&core.read_snapshot())
        })
    }

    /// Starts a terminal session and shows it in `target` (a [`terminal_target`]
    /// discriminant) of window `win`, `0` meaning Neovim's current window. An empty
    /// `command` runs the user's shell; any other runs as `/bin/sh -c <command>`.
    ///
    /// Returns the session id, or `0` when the session could not be started or bound,
    /// for an unknown `target`, or once the core is shut down. Blocks as
    /// [`WolfCore::open_terminal`] does.
    #[must_use]
    pub fn open_terminal(&self, win: i64, target: u8, command: String) -> u64 {
        guarded(Some(self), 0, || {
            let Some(target) = terminal_target_from_ffi(win, target) else {
                return 0;
            };
            let command = (!command.is_empty()).then(|| TerminalCommand {
                program: PathBuf::from("/bin/sh"),
                args: vec!["-c".to_owned(), command],
            });
            self.core
                .borrow()
                .as_ref()
                .and_then(|core| core.open_terminal(target, command))
                .map_or(0, |id| id.0)
        })
    }

    /// Shows running session `id` in `target` of window `win`, as
    /// [`open_terminal`](Self::open_terminal) places a new one. `false` for an id with no
    /// running session, an unknown `target`, or a shut-down core.
    #[must_use]
    pub fn bind_terminal(&self, id: u64, win: i64, target: u8) -> bool {
        guarded(Some(self), false, || {
            let Some(target) = terminal_target_from_ffi(win, target) else {
                return false;
            };
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.bind_terminal(TerminalId(id), target))
        })
    }

    /// Queues a [`bind_terminal`](Self::bind_terminal) behind every input queued before it,
    /// through [`WolfCore::queue_bind_terminal`]. `false`, queueing nothing, for an id with
    /// no running session, an unknown `target`, or a shut-down core. Never blocks.
    #[must_use]
    pub fn queue_bind_terminal(&self, id: u64, win: i64, target: u8) -> bool {
        guarded(Some(self), false, || {
            let Some(target) = terminal_target_from_ffi(win, target) else {
                return false;
            };
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.queue_bind_terminal(TerminalId(id), target))
        })
    }

    /// The directory session `id`'s shell is in, through [`WolfCore::terminal_cwd`], which a
    /// front-end persists as a terminal leaf's path. `""` for an unknown session, an
    /// unreadable cwd, or a shut-down core.
    #[must_use]
    pub fn terminal_cwd(&self, id: u64) -> String {
        guarded(Some(self), String::new(), || {
            self.core
                .borrow()
                .as_ref()
                .and_then(|core| core.terminal_cwd(TerminalId(id)))
                .map(|cwd| cwd.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
    }

    /// Session `id`'s latest published frame, or the empty frame (version `0`, `0x0`)
    /// for an unknown id or a shut-down core. Shares the frame rather than copying it.
    #[must_use]
    pub fn terminal_frame(&self, id: u64) -> FfiTerminalFrame {
        guarded(Some(self), FfiTerminalFrame { frame: None }, || {
            FfiTerminalFrame {
                frame: self
                    .core
                    .borrow()
                    .as_ref()
                    .and_then(|core| core.terminal_frame(TerminalId(id))),
            }
        })
    }

    /// Maps `ev` into a [`wolf_core::KeyEvent`] and sends it to session `id` through
    /// core's `<C-w>` router. A no-op on an unrecognized kind or a shut-down core.
    pub fn terminal_key(&self, id: u64, ev: FfiKeyEvent) {
        guarded(Some(self), (), || {
            if let Some(key) = key_event_from_ffi(&ev) {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.terminal_key(TerminalId(id), key);
                }
            }
        })
    }

    /// Sends `text` to session `id` as typed. A no-op once the core is shut down.
    pub fn terminal_text(&self, id: u64, text: String) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.terminal_text(TerminalId(id), &text);
            }
        })
    }

    /// Pastes `text` into session `id`, bracketed when its program set mode 2004. A
    /// no-op once the core is shut down.
    pub fn terminal_paste(&self, id: u64, text: String) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.terminal_paste(TerminalId(id), &text);
            }
        })
    }

    /// A mouse event over session `id`'s pane. `kind` is a [`terminal_mouse_kind`]
    /// discriminant, `button` a [`mouse_button`] one ([`mouse_button::NONE`] for motion
    /// with nothing held) and `mods` a [`terminal_mods`] bitset. `x` and `y` are pixels
    /// from the content area's top-left, in the cell pixels of the last
    /// [`resize_terminal`](Self::resize_terminal). An unknown discriminant drops it.
    pub fn terminal_mouse(&self, id: u64, kind: u8, button: u8, x: f64, y: f64, mods: u8) {
        guarded(Some(self), (), || {
            let kind = match kind {
                terminal_mouse_kind::PRESS => TerminalMouseKind::Press,
                terminal_mouse_kind::RELEASE => TerminalMouseKind::Release,
                terminal_mouse_kind::MOTION => TerminalMouseKind::Motion,
                _ => return,
            };
            let button = match button {
                mouse_button::LEFT => Some(MouseButton::Left),
                mouse_button::RIGHT => Some(MouseButton::Right),
                mouse_button::MIDDLE => Some(MouseButton::Middle),
                mouse_button::NONE => None,
                _ => return,
            };
            if let Some(core) = self.core.borrow().as_ref() {
                core.terminal_mouse(
                    TerminalId(id),
                    TerminalMouseEvent {
                        kind,
                        button,
                        x: x as f32,
                        y: y as f32,
                        shift: mods & terminal_mods::SHIFT != 0,
                        ctrl: mods & terminal_mods::CTRL != 0,
                        alt: mods & terminal_mods::ALT != 0,
                    },
                );
            }
        })
    }

    /// A wheel scroll of `lines` over session `id`'s pane, `direction` a [`scroll_dir`]
    /// discriminant and the rest as [`terminal_mouse`](Self::terminal_mouse). An unknown
    /// direction drops it.
    pub fn terminal_scroll(&self, id: u64, direction: u8, lines: u16, x: f64, y: f64, mods: u8) {
        guarded(Some(self), (), || {
            let direction = match direction {
                scroll_dir::UP => ScrollDirection::Up,
                scroll_dir::DOWN => ScrollDirection::Down,
                scroll_dir::LEFT => ScrollDirection::Left,
                scroll_dir::RIGHT => ScrollDirection::Right,
                _ => return,
            };
            if let Some(core) = self.core.borrow().as_ref() {
                core.terminal_scroll(
                    TerminalId(id),
                    TerminalScrollEvent {
                        direction,
                        lines,
                        x: x as f32,
                        y: y as f32,
                        shift: mods & terminal_mods::SHIFT != 0,
                        ctrl: mods & terminal_mods::CTRL != 0,
                        alt: mods & terminal_mods::ALT != 0,
                    },
                );
            }
        })
    }

    /// Moves session `id`'s viewport so that row `offset` of its scrollback is its first, as a
    /// scrollbar's drag or click asks, through [`WolfCore::terminal_scroll_to`]. A no-op for an
    /// unknown id or once the core is shut down.
    pub fn terminal_scroll_to(&self, id: u64, offset: u64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.terminal_scroll_to(TerminalId(id), offset);
            }
        })
    }

    /// Reports session `id`'s pane gaining or losing focus, or the window's activation.
    /// A no-op once the core is shut down.
    pub fn terminal_focus(&self, id: u64, gained: bool) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.terminal_focus(TerminalId(id), gained);
            }
        })
    }

    /// Marks session `id` shown or not, by whether a pane on screen displays it; one that is
    /// not publishes no frame and fires no wake until it is shown again
    /// ([`WolfCore::set_terminal_shown`]). A no-op once the core is shut down.
    pub fn set_terminal_shown(&self, id: u64, shown: bool) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.set_terminal_shown(TerminalId(id), shown);
            }
        })
    }

    /// Sizes session `id` and its pty to `cols` by `rows` cells of `cell_w_px` by
    /// `cell_h_px` pixels. A no-op once the core is shut down.
    pub fn resize_terminal(&self, id: u64, cols: u16, rows: u16, cell_w_px: u32, cell_h_px: u32) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.resize_terminal(TerminalId(id), cols, rows, cell_w_px, cell_h_px);
            }
        })
    }

    /// Kill Terminal's call: hangs terminal `id` up, shown or hidden, through
    /// [`WolfCore::close_terminal`]. A no-op once the core is shut down.
    pub fn close_terminal(&self, id: u64) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.close_terminal(TerminalId(id));
            }
        })
    }

    /// The running sessions' ids, ascending; empty once the core is shut down.
    #[must_use]
    pub fn live_terminals(&self) -> Vec<u64> {
        guarded(Some(self), Vec::new(), || {
            self.core.borrow().as_ref().map_or_else(Vec::new, |core| {
                core.live_terminals().into_iter().map(|id| id.0).collect()
            })
        })
    }

    /// Show Terminal's call: shows running terminal `id` in the active pane through
    /// [`WolfCore::show_terminal`]. `false` for an id with no running terminal or a shut-down
    /// core. Never blocks.
    #[must_use]
    pub fn show_terminal(&self, id: u64) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.show_terminal(TerminalId(id)))
        })
    }

    /// Rename Terminal's call: names running terminal `id` `name` through
    /// [`WolfCore::rename_terminal`], trimmed, or its default name when that leaves nothing.
    /// `false` for an id with no running terminal or a shut-down core.
    #[must_use]
    pub fn rename_terminal(&self, id: u64, name: String) -> bool {
        guarded(Some(self), false, || {
            self.core
                .borrow()
                .as_ref()
                .is_some_and(|core| core.rename_terminal(TerminalId(id), &name))
        })
    }

    /// New Terminal's call: opens a new terminal in Neovim's current window, the drawer
    /// included, through [`WolfCore::new_terminal`]. A no-op once the core is shut down.
    pub fn new_terminal(&self) {
        guarded(Some(self), (), || {
            if let Some(core) = self.core.borrow().as_ref() {
                core.new_terminal();
            }
        })
    }

    /// Each running terminal, ascending by id, through [`WolfCore::terminal_list`]; empty once
    /// the core is shut down.
    #[must_use]
    pub fn terminal_list(&self) -> Vec<FfiTerminalInfo> {
        guarded(Some(self), Vec::new(), || {
            self.core.borrow().as_ref().map_or_else(Vec::new, |core| {
                core.terminal_list()
                    .into_iter()
                    .map(FfiTerminalInfo::from_info)
                    .collect()
            })
        })
    }

    /// The text of session `id`'s selection, for Copy; empty when nothing is selected,
    /// for an unknown id, or once the core is shut down.
    #[must_use]
    pub fn terminal_selection_text(&self, id: u64) -> String {
        guarded(Some(self), String::new(), || {
            self.core
                .borrow()
                .as_ref()
                .and_then(|core| core.terminal_selection_text(TerminalId(id)))
                .unwrap_or_default()
        })
    }
}

/// Maps an [`FfiKeyEvent`] into a [`wolf_core::KeyEvent`], or `None` if the event
/// carries no logical key (e.g. an unrecognized `kind`).
///
/// `kind` discriminants are the single source of truth shared with the Swift
/// `WolfKeyMap`; see the [`kind`] module.
pub(crate) fn key_event_from_ffi(ev: &FfiKeyEvent) -> Option<KeyEvent> {
    let key = match ev.kind {
        kind::CHAR => Key::Char(char::from_u32(ev.ch)?),
        kind::ENTER => Key::Enter,
        kind::ESC => Key::Esc,
        kind::TAB => Key::Tab,
        kind::BACKSPACE => Key::Backspace,
        kind::DELETE => Key::Delete,
        kind::LEFT => Key::Left,
        kind::RIGHT => Key::Right,
        kind::UP => Key::Up,
        kind::DOWN => Key::Down,
        kind::HOME => Key::Home,
        kind::END => Key::End,
        kind::PAGE_UP => Key::PageUp,
        kind::PAGE_DOWN => Key::PageDown,
        kind::FUNCTION => Key::F(ev.fnum),
        kind::INSERT => Key::Insert,
        _ => return None,
    };
    Some(KeyEvent {
        key,
        ctrl: ev.ctrl,
        shift: ev.shift,
        alt: ev.alt,
        meta: ev.meta,
    })
}

/// Maps a [`terminal_target`] discriminant and window into a [`TerminalTarget`], or
/// `None` for an unknown discriminant.
fn terminal_target_from_ffi(win: i64, target: u8) -> Option<TerminalTarget> {
    let orientation = match target {
        terminal_target::WINDOW => return Some(TerminalTarget::Window(win)),
        terminal_target::SPLIT_HORIZONTAL => SplitOrientation::Horizontal,
        terminal_target::SPLIT_VERTICAL => SplitOrientation::Vertical,
        _ => return None,
    };
    Some(TerminalTarget::Split { win, orientation })
}

/// Maps an [`FfiMouseEvent`] into a [`wolf_core::MouseEvent`], or `None` if the
/// `button` or `action` carries an unrecognized discriminant.
///
/// The `button` / `action` discriminants are the single source of truth shared
/// with the Swift `PaneContainerView`; see the [`mouse_button`] / [`mouse_action`]
/// modules. `grid` / `row` / `col` are forwarded verbatim (grid-local under
/// `ext_multigrid`).
pub(crate) fn mouse_event_from_ffi(ev: &FfiMouseEvent) -> Option<MouseEvent> {
    Some(MouseEvent {
        button: mouse_button_from_ffi(ev.button)?,
        action: mouse_action_from_ffi(ev.action)?,
        grid: ev.grid,
        row: ev.row,
        col: ev.col,
        ctrl: ev.ctrl,
        shift: ev.shift,
        alt: ev.alt,
    })
}

/// Maps `ev` and `hit`, what window `win`'s edit-in-place page answered under the pointer, into
/// an [`InputEvent::PageMouse`], or `None` if `ev`'s `button` or `action` carries an
/// unrecognized discriminant. `hit` is carried unread.
pub(crate) fn page_mouse_from_ffi(win: i64, hit: String, ev: &FfiPageMouse) -> Option<InputEvent> {
    Some(InputEvent::PageMouse {
        win,
        hit,
        button: mouse_button_from_ffi(ev.button)?,
        action: mouse_action_from_ffi(ev.action)?,
        clicks: ev.clicks,
        ctrl: ev.ctrl,
        shift: ev.shift,
        alt: ev.alt,
    })
}

/// The [`MouseButton`] of a [`mouse_button`] discriminant, or `None` for an unrecognized one or
/// for `NONE`, which only [`WolfCoreHandle::terminal_mouse`] takes.
pub(crate) fn mouse_button_from_ffi(button: u8) -> Option<MouseButton> {
    match button {
        mouse_button::LEFT => Some(MouseButton::Left),
        mouse_button::RIGHT => Some(MouseButton::Right),
        mouse_button::MIDDLE => Some(MouseButton::Middle),
        _ => None,
    }
}

/// The [`MouseAction`] of a [`mouse_action`] discriminant, or `None` for an unrecognized one.
pub(crate) fn mouse_action_from_ffi(action: u8) -> Option<MouseAction> {
    match action {
        mouse_action::PRESS => Some(MouseAction::Press),
        mouse_action::RELEASE => Some(MouseAction::Release),
        mouse_action::DRAG => Some(MouseAction::Drag),
        _ => None,
    }
}

/// Maps an [`FfiScrollEvent`] into a [`wolf_core::ScrollEvent`], or `None` if the
/// `direction` carries an unrecognized discriminant.
///
/// The `direction` discriminants are the single source of truth shared with the
/// Swift `PaneContainerView`; see the [`scroll_dir`] module. `grid` / `row` / `col`
/// are forwarded verbatim (grid-local under `ext_multigrid`).
pub(crate) fn scroll_event_from_ffi(ev: &FfiScrollEvent) -> Option<ScrollEvent> {
    let direction = match ev.direction {
        scroll_dir::UP => ScrollDirection::Up,
        scroll_dir::DOWN => ScrollDirection::Down,
        scroll_dir::LEFT => ScrollDirection::Left,
        scroll_dir::RIGHT => ScrollDirection::Right,
        _ => return None,
    };
    Some(ScrollEvent {
        direction,
        grid: ev.grid,
        row: ev.row,
        col: ev.col,
    })
}

/// `(line, col)` for [`WolfCore::place_file`], or `None` when `line` is `0`: a line is 1-based.
fn position(line: u64, col: u64) -> Option<(u64, u64)> {
    (line != 0).then_some((line, col))
}

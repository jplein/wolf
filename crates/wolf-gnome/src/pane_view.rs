//! The native GTK pane-tree view for `wolf-gnome` (the split-panes UI).
//!
//! This is the GTK glue that turns the pane layout core publishes
//! ([`wolf_core::PaneLayout`]) into a live tree of nested `gtk::Paned`s, one `gtk::DrawingArea`
//! per pane, plus a one-row **cmdline strip** along the bottom. It mirrors the
//! `tree_view.rs` / `picker.rs` patterns: `Rc`/`RefCell`/`Cell` interior mutability
//! on the single GTK main thread, a `Weak` upgrade inside every widget closure to
//! avoid reference cycles, and short snapshot/borrow scopes (never held across a
//! `WolfCore` call).
//!
//! The `pane_view/*.rs` files are its child modules, one concern each, so that they read
//! `PaneInner`'s private fields.
//!
//! ## Per-pane render
//!
//! Each pane binds to a Neovim window (`win`) and its grid (`>= 2`, resolved via
//! `win_pos`; pending until then). A pane's draw func ([`paint`]) paints ITS grid through its
//! [`GridCanvas`], and the cursor is drawn only in the pane that owns the cursor's grid
//! (`cursor.grid`). Panes NEVER paint grid 1. A render wake redraws only the panes whose paint
//! sample changed since their last draw.
//!
//! A pane's `DrawingArea` is larger than its grid: it also carries a two-line
//! **statusbar strip** along the top and a uniform padding on all four sides, both
//! painted into the same area by [`PaneInner::draw_pane`] rather than being
//! widgets of their own (`notes/wolf-gnome/window-structure.md` records why). Every
//! pixel-to-grid conversion in the pane view therefore routes through
//! [`crate::editor_inset`] — the resizer subtracts the chrome before dividing, and
//! the pointer paths translate a pane-local point into grid-local space before
//! [`crate::cell_at`]. The strip's own rulebook is [`crate::statusbar_layout`].
//!
//! ## The published layout
//!
//! The pane tree, the drawer, the active and the zoomed pane are core's pane model's
//! (`specs/pane-model.md`). Each wake of a tab advances it once, through
//! `WolfCore::sync_panes` in `TabHandle::wake_pass`, and [`PaneHandle::on_render_wake`] reads
//! the layout that sync published ([`PaneInner::read_layout`]): it binds widgets to the
//! published panes and drops those of the panes it no longer holds. It rebuilds the pane area
//! only when the tree's shape, the drawer or the zoom changed, never for a weight alone, since a
//! rebuild destroys every paned, the one a drag is moving included.
//!
//! Every split, close, focus, zoom, drawer toggle, divider drag, pane drag and placed file goes to
//! core as an operation, and one sent outside a wake reads the layout at once
//! ([`PaneInner::apply_layout`]).
//!
//! ## Layout restore
//!
//! Core captures and saves the tab (`wolf_core::saved_tab`); this module hands it the
//! restore, each preview's reported scroll and the hold on each restored edit pane's view.
//!
//! - **Restore.** [`PaneHandle::request_layout_rebuild`] hands the saved tab to
//!   `WolfCore::restore_panes` at launch. Core's pane model rebuilds it against the tab's
//!   own Neovim on a later sync and applies the saved focus, zoom and drawer
//!   (`specs/pane-model.md#restoring-a-saved-tab`). Once the published `restore` phase
//!   leaves `Waiting`, [`PaneInner::seed_restored_views`] seeds each preview's saved scroll
//!   and each edit pane's saved view, and [`PaneInner::apply_pending_views`] applies each
//!   edit pane's view again once the tab's shown grids have settled. Core holds that view
//!   (`WolfCore::hold_view`) until then, so a capture keeps the seed.
//! - **Scroll.** A page reports its scroll, which goes to core
//!   (`WolfCore::set_preview_scroll`) unless a restored scroll still waits to apply.
//!
//! ## Terminal panes
//!
//! A pane whose window `Snapshot::win_buffers` binds to a session paints that session's
//! frame through its own [`TerminalCanvas`] instead of the placeholder's grid, sizes the
//! session from its content area each wake ([`PaneInner::sync_terminal_sizes`]), and
//! reports focus through [`PaneHandle::sync_terminal_focus`]. Keys, committed text, Copy
//! and Paste reach the session through [`PaneHandle::active_terminal`], which
//! `crate::window` and `crate::shell` ask.
//!
//! ## Focus: the pane areas are deliberately NOT focus targets
//!
//! Pane `DrawingArea`s are ephemeral — the view drops one whenever core's layout drops
//! its pane — so they are never made focusable and nothing ever calls
//! `grab_focus` on them. GTK keyboard focus stays on the persistent
//! [`PaneInner::cmdline_area`], which is the focus-return target
//! [`PaneHandle::cmdline_widget`] already documents for the picker and the tree.
//! See `notes/wolf-gnome/window-structure.md` for the defect this prevents.
//!
//! That invariant is more than a structural argument: it is executed end to
//! end by the cage smoke `click_then_close_keeps_keyboard_input_alive_under_cage`
//! in `crates/wolf-gnome/tests/smoke_headless/pointer.rs`, which CLICKS a pane, closes that
//! same pane, and asserts keys still reach Neovim afterwards. Read its doc comment
//! before touching any of this: making it red takes a THREE-part revert (restore
//! `focusable(true)`, restore `area.grab_focus()` in `on_pane_clicked`, AND neuter
//! the `rebuild_pane_area` guard below), and it proves the COMPOSITE invariant
//! rather than the `focusable(false)` half in isolation.
//!
//! The pane areas are not the only ephemeral widget under `pane_area`, though: the
//! inner `gtk::Paned` DIVIDERS are rebuilt from scratch on every
//! [`PaneInner::rebuild_pane_area`], and `GtkPaned` sets `focusable = TRUE` in
//! `gtk_paned_init` (GTK 4.22.4, `gtk/gtkpaned.c:1510`). We cannot make those
//! non-focusable — GTK owns them — so `rebuild_pane_area` carries a guard instead:
//! if the toplevel's focus widget is inside `pane_area` when the teardown starts,
//! focus is returned to `cmdline_area` once the rebuild has settled.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use gtk::{gio, glib};

use wolf_core::app_state::{Node, TabContent};
use wolf_core::saved_tab::{restored_views, PaneView};
use wolf_core::WolfConfig;
#[cfg(doc)]
use wolf_core::WolfCore;
use wolf_core::{
    EditMode, OpenWait, OtherSide, PaneBinding, PaneLayout, PaneOp, PaneStatus, PreviewTheme,
    RestorePhase, TerminalCommand, TerminalId, WindowCursor,
};

use crate::app;
use crate::drawer::DrawerShare;
use crate::editor_inset::{self, ColumnCap, GridRect, EDITOR_PADDING_PX};
use crate::font_size_ui::{self, FontSizeChange};
use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::grid_canvas::GridCanvas;
use crate::layout::{self, PaneId};
use crate::mouse::{PaneScroll, ScrollAccumulator};
use crate::page_host::{self, HostedPage, PageKind};
use crate::page_presentation::{CellAnchor, HitAsks, ViewAsks};
use crate::pane_drag::PaneDrag;
use crate::pane_mode_ui;
use crate::preview_theme_ui;
use crate::preview_ui::{self, AppLoads, FullLoad, LoadInFlight, PreviewLoad};
use crate::ready_seam;
use crate::refusal;
use crate::statusbar_layout::{
    self, StatusbarLayout, STATUSBAR_LINE_GAP, STATUSBAR_VERTICAL_PADDING,
};
use crate::tab_view::CoreCell;
use crate::terminal::canvas::TerminalCanvas;
use crate::terminal::geometry::TerminalSize;
use crate::{grid_size_for, CellMetrics};

mod cmdline;
mod divider;
mod drag;
mod paint;
mod pointer;
mod preview;
mod scrollbar_control;
mod statusbar_font;
mod terminal;

use cmdline::strip_height;
use divider::{
    build_drawer_paned, build_layout_widget, reapply_drawer_divider, BuildCtx, DividerGuard,
};
use drag::HeldPress;
use paint::PaneSample;
use scrollbar_control::HeldThumb;
use statusbar_font::{strip_font, ui_font_family};

pub use preview::{new_preview_view, preview_patch_script};

/// Divisor to convert an 8-bit color channel (0–255) to Cairo's 0.0–1.0 range.
const RGB_MAX: f64 = 255.0;

/// The widgets and pointer state bound to one pane: its Neovim window handle, its
/// grid (pending until `win_pos` is observed), its host overlay and drawing area
/// (both reused across rebuilds by id), the per-pane mouse/scroll bookkeeping, the
/// statusbar text cached on the last wake, and — for a pane that hosts a page — the
/// page, its web view, the body that view's document holds and the full load in flight to it.
///
/// Every mutable field is a `Cell` where its type allows, because all access is on
/// the single GTK main thread and a `Cell` cannot have a borrow accidentally held
/// across a [`WolfCore`] call (the rule this whole module follows). A field whose type is
/// not `Copy`, such as `status` ([`PaneStatus`] owns `String`s), is a `RefCell` obeying the
/// same rule by discipline instead. Each is borrowed only inside a single statement or a
/// block that makes no core call — cloned or copied out where it is read, written where its
/// filler writes it — and no such borrow is ever live across a core call.
struct PaneWidgets {
    /// The Neovim window handle this pane is bound to.
    win: i64,
    /// The grid id this pane paints, or `None` until resolved via `grid_for_win`.
    grid: Cell<Option<u64>>,
    /// The pane's leaf widget: a `gtk::Overlay` whose main child is `area` and whose
    /// only overlay child is the page's `web` view, when there is one.
    ///
    /// **This — not `area` — is what the `gtk::Paned` tree parents**, which is what
    /// keeps a web view attached across every split, close and divider drag: a
    /// rebuild re-parents the host, and the view is the host's child rather than the
    /// tree's. Unparenting it instead would cost a WebProcess respawn and a fresh
    /// cold load (about 110 ms from the call) on every layout change.
    host: gtk::Overlay,
    /// The pane's drawing area (reused by [`PaneId`] across tree rebuilds).
    area: gtk::DrawingArea,
    /// The grid captured at PRESS, pinning the drag target for the rest of the
    /// sequence. Set on drag-begin, read on
    /// update/end, cleared on end. Pinning is what makes a drag that leaves the
    /// pane keep targeting the pane it STARTED in.
    drag_grid: Cell<Option<u64>>,
    /// The GDK button number captured at PRESS, pinned alongside `drag_grid` for
    /// the rest of the sequence. See [`PaneInner::send_pane_mouse`] for why the
    /// BUTTON is pinned while the MODIFIERS are deliberately re-read live.
    drag_button: Cell<Option<u32>>,
    /// This pane's scroll bookkeeping: the carried sub-threshold remainder plus
    /// the grid it was last applied to, as ONE pure value
    /// ([`crate::mouse::PaneScroll`]) so the reset-on-grid-change rule is
    /// unit-tested rather than living untestably in this file.
    scroll: Cell<PaneScroll>,
    /// The last WIDGET-LOCAL pointer position, recorded by the motion controller.
    /// Its ONLY consumer is the scroll handler, because GTK's `scroll` signal
    /// carries no coordinates of its own.
    pointer: Cell<(f64, f64)>,
    /// This pane's statusbar strings, read from `WolfCore::pane_status` once per
    /// full pass by [`PaneInner::refresh_pane_state`], and for a terminal pane once per
    /// terminal pass by [`PaneInner::refresh_terminal_status`].
    ///
    /// Cached rather than read at paint time: [`PaneInner::read_pane`] holds a snapshot
    /// read guard while `pane_status` takes `read_snapshot()` again internally, and
    /// `shell.rs`'s borrow-discipline section records that a re-entrant read can deadlock
    /// behind a queued writer. The wake's redraw sample reads the cache too.
    status: RefCell<PaneStatus>,
    /// This pane's window's `b:wolf_full_width`, read once per wake alongside
    /// `status`.
    ///
    /// Cached rather than read at use time so the paint, the pointer translation
    /// and the resize request cannot disagree INSIDE ONE FRAME — a click landing in
    /// a cell the painter did not draw is exactly what a mid-frame change of the cap
    /// produces. It is also read from the same place for the same reason `status`
    /// is: `WolfCore::full_width_for_win` takes `read_snapshot()` internally, which
    /// [`PaneInner::read_pane`] already holds.
    full_width: Cell<bool>,
    /// The `(cols, rows)` this pane last ASKED Neovim for.
    ///
    /// Compared against, never against the snapshot's live grid dimensions: the
    /// resize is fire-and-forget and Neovim answers on a later flush, so comparing
    /// against the snapshot would re-request the same size on every wake until it
    /// caught up.
    requested_grid: Cell<Option<(u16, u16)>>,
    /// The page this pane hosts, a preview's or an edit-in-place pane's, or `None` when it
    /// hosts none. Filled once per wake by [`PaneInner::refresh_pane_state`] through
    /// [`page_host::hosted_page`] from `Snapshot::previews` and `Snapshot::in_place`, keyed
    /// by this pane's own `win`.
    ///
    /// It is the ONE per-pane page predicate: the statusbar source,
    /// [`PaneInner::draw_pane`]'s grid skip, [`PaneInner::sync_preview_view`]'s
    /// create/remove decision, the pointer's forwarding and a clicked link all read it,
    /// so a pane cannot host a page for one of them and a grid for another.
    page: RefCell<Option<HostedPage>>,
    /// This pane's web view, created when it first hosts a page and dropped when it
    /// stops ([`PaneInner::sync_preview_view`]).
    ///
    /// Lazily rather than eagerly: a `WebView` spawns its own WebProcess, and N of
    /// them at launch would move every existing cage smoke's timing budget.
    web: RefCell<Option<webkit6::WebView>>,
    /// The load, its source, body version and theme, of the body this pane's view's document
    /// holds, read by [`preview_ui::pushed_body_update`]. It is set when a body is patched or
    /// swapped in or a full load finishes, `None` for a view that holds none, and cleared with
    /// the view itself.
    loaded: Cell<Option<PreviewLoad>>,
    /// The full load [`PaneInner::load_preview_document`] handed the view that has not reached
    /// `LoadEvent::Finished` ([`preview_ui::LoadInFlight`]). The view takes no pushed body while
    /// it is pending. It belongs to the view and is cleared with it.
    load_in_flight: Cell<LoadInFlight>,
    /// The join of `page` and `Snapshot::preview_bodies` for THIS
    /// wake, filled beside `page` by [`PaneInner::refresh_pane_state`] and
    /// compared against `loaded` by [`PaneInner::apply_pushed_bodies`]. `None` while
    /// core has pushed no body for the pane's source.
    current_load: Cell<Option<PreviewLoad>>,
    /// The root style ([`crate::preview_width::root_style`]) the view's page carries or was last
    /// sent, or empty for none. It belongs to the view and is cleared beside `loaded`.
    root_style: RefCell<String>,
    /// The loads [`PaneInner::load_preview_document`] handed the view that WebKit has not yet
    /// asked about, which its `decide-policy` handler admits. It belongs to the view and is
    /// cleared with it.
    app_loads: RefCell<AppLoads>,
    /// The fragment a CROSS-FILE link click asked to scroll to, waiting for the
    /// linked document's `LoadEvent::Finished` edge.
    ///
    /// It belongs to the VIEW, not to the pane — cleared beside `loaded` when the
    /// view goes — because a fragment held for a document that no
    /// longer exists would be applied to whatever loads next.
    ///
    /// A successful `preview_file` writes this slot UNCONDITIONALLY, to `Some` or to
    /// `None` ([`PaneInner::on_preview_link`]). Writing it only for a `Some` leaves a
    /// stale fragment behind: click a cross-file link carrying `#a`, then before the
    /// render lands click another carrying none, and the second file scrolls to the
    /// first file's anchor.
    pending_fragment: RefCell<Option<String>>,
    /// A saved scroll waiting for its page's `LoadEvent::Finished` edge
    /// ([`PaneInner::on_preview_load_finished`]): a restored preview's, or the one the pane's
    /// history recorded for the preview it arrived at ([`crate::preview_ui::arrives`]). While it
    /// waits, no scroll is reported to core, which keeps the saved one rather than the
    /// top-of-page scroll the page reports at load.
    pending_scroll: Cell<Option<f64>>,
    /// The scroll fraction the page last reported and core took, which a theme change's full
    /// load carries across ([`preview_ui::changes_theme`]); `None` until the document the view
    /// holds reports one.
    last_scroll: Cell<Option<f64>>,
    /// The presentation the view's page was last given ([`PaneInner::present_page_frame`]), so
    /// what the page holds. It belongs to the view and is cleared with it, at a kind change and
    /// at a full load ([`PaneWidgets::drop_page_records`]).
    presented: RefCell<Option<String>>,
    /// The match string the view's page was last handed for its `paint()`
    /// ([`PaneInner::present_page_frame`]). It is cleared with `presented`.
    page_paint: RefCell<Option<String>>,
    /// The body the view's page holds, as the last swap of a frame's body with its version, or the
    /// last patch it took, gave it, from which the next frame's body is patched
    /// ([`PaneInner::present_page_frame`]). It is cleared with `presented`.
    held_body: RefCell<Option<wolf_core::PreviewBody>>,
    /// Core's question about its raw-markup blocks and the body version the view's edit-in-place
    /// page was last handed with it ([`PaneInner::present_page_frame`]). It is cleared with
    /// `presented`.
    raw_handed: RefCell<Option<(String, u64)>>,
    /// The full loads handed to the view ([`FullLoad`]), in flight from a `load_html` to the
    /// `LoadEvent::Finished` of the last load handed, during which nothing is presented to its
    /// page. It belongs to the view and is cleared with it.
    full_load: Cell<FullLoad>,
    /// Whether the page was asked its grid ([`crate::page_presentation::ASK_GRID_JS`]) since it
    /// last became an edit-in-place page or the pane's grid changed. It belongs to the view and is
    /// cleared with it.
    grid_asked: Cell<bool>,
    /// The asks of the edit-in-place page's view and the answer last forwarded to core
    /// ([`PaneInner::ask_page_view`]). It is cleared with `presented`.
    view_asks: RefCell<ViewAsks>,
    /// The pager presentation the view's preview page was last handed
    /// ([`PaneInner::present_pager`]). It belongs to the view and is cleared with it, at a full
    /// load and while the page is an edit-in-place one ([`PaneWidgets::drop_pager_records`]).
    pager_handed: RefCell<Option<String>>,
    /// The asks of the preview page's view and the answer last forwarded to core
    /// ([`PaneInner::ask_page_view`]). It is cleared with `pager_handed`.
    pager_asks: RefCell<ViewAsks>,
    /// The match string and body version the view's preview page was last handed for its
    /// `__wolfPager.paint` ([`PaneInner::present_pager`]). It is cleared with `pager_handed`.
    pager_paint: RefCell<Option<(String, u64)>>,
    /// Core's question about its raw-markup blocks and the body version the view's preview page
    /// was last handed with it ([`PaneInner::present_pager`]). It is cleared with `pager_handed`.
    pager_raw_handed: RefCell<Option<(String, u64)>>,
    /// The asks of the page's `hit()` and the presses, drags and releases that wait for them
    /// ([`PaneInner::ask_page_hit`]). It belongs to the view and is cleared with it.
    hit_asks: RefCell<HitAsks>,
    /// A restored edit pane's saved view, waiting for its tab's shown grids to settle
    /// ([`PaneInner::apply_pending_views`]). While it waits, core holds the pane's view
    /// (`WolfCore::hold_view`), so a capture keeps the seed rather than the top line Neovim
    /// re-scrolled the window to.
    pending_view: Cell<Option<WindowCursor>>,
    /// The terminal session this pane's window shows, from `Snapshot::win_buffers`, or `None`
    /// for an editor pane. Filled once per wake by [`PaneInner::refresh_pane_state`].
    ///
    /// The ONE terminal-pane predicate: the paint, the pointer routing, the sizing and the
    /// key routing behind [`PaneHandle::active_terminal`] all read it.
    terminal: Cell<Option<TerminalId>>,
    /// The painted cells of `terminal`'s frame, created on its first draw and dropped
    /// whenever `terminal` changes, so a canvas never blits another session's cells.
    canvas: RefCell<Option<TerminalCanvas>>,
    /// The painted rows of the grid frame this pane paints, created on its first draw and
    /// dropped whenever `terminal` changes.
    grid_canvas: RefCell<Option<GridCanvas>>,
    /// The sample this pane's last draw painted, which [`PaneInner::queue_damaged`] compares
    /// with the wake's own; `None` before its first draw.
    painted: RefCell<Option<PaneSample>>,
    /// The session captured at a terminal PRESS, pinned with `drag_button` for the rest of
    /// the sequence, as `drag_grid` is for an editor pane.
    drag_terminal: Cell<Option<TerminalId>>,
}

impl PaneWidgets {
    /// Binds `area` to window `win` (and `grid`, when already resolved), wraps it in
    /// the pane's host overlay, and zeroes the pointer state.
    ///
    /// [`PaneInner::bind_widgets`] makes one for each pane a published layout binds.
    fn new(win: i64, grid: Option<u64>, area: gtk::DrawingArea) -> Self {
        let host = gtk::Overlay::builder().hexpand(true).vexpand(true).build();
        host.set_child(Some(&area));
        // No focus may enter: `focusable(false)` keeps the host out, `can_focus(false)` every descendant
        // (a later WebView too). `click_then_close_keeps_keyboard_input_alive_under_cage` pins the wedge.
        host.set_focusable(false);
        host.set_can_focus(false);
        Self {
            win,
            grid: Cell::new(grid),
            host,
            area,
            drag_grid: Cell::new(None),
            drag_button: Cell::new(None),
            scroll: Cell::new(PaneScroll::new()),
            pointer: Cell::new((0.0, 0.0)),
            // The unnamed-buffer shape, taken from the same pure seam the live
            // value comes from rather than hand-written here.
            status: RefCell::new(wolf_core::pane_status("", None, None)),
            full_width: Cell::new(false),
            requested_grid: Cell::new(None),
            page: RefCell::new(None),
            web: RefCell::new(None),
            loaded: Cell::new(None),
            load_in_flight: Cell::new(LoadInFlight::default()),
            current_load: Cell::new(None),
            root_style: RefCell::new(String::new()),
            app_loads: RefCell::new(AppLoads::default()),
            pending_fragment: RefCell::new(None),
            pending_scroll: Cell::new(None),
            last_scroll: Cell::new(None),
            presented: RefCell::new(None),
            page_paint: RefCell::new(None),
            held_body: RefCell::new(None),
            raw_handed: RefCell::new(None),
            full_load: Cell::new(FullLoad::Idle),
            grid_asked: Cell::new(false),
            view_asks: RefCell::new(ViewAsks::default()),
            pager_handed: RefCell::new(None),
            pager_paint: RefCell::new(None),
            pager_raw_handed: RefCell::new(None),
            pager_asks: RefCell::new(ViewAsks::default()),
            hit_asks: RefCell::new(HitAsks::default()),
            pending_view: Cell::new(None),
            terminal: Cell::new(None),
            canvas: RefCell::new(None),
            grid_canvas: RefCell::new(None),
            painted: RefCell::new(None),
            drag_terminal: Cell::new(None),
        }
    }

    /// Drops what the pane records as handed to its page: the presentation, the match string, the
    /// body it holds, the raw-markup question and the asks of its view with the view last
    /// forwarded. The view's teardown, a kind change and a full load call it, so a page that comes
    /// back is handed each string again and forwards its view again
    /// (`specs/edit-in-place.md#presenting-frames`).
    fn drop_page_records(&self) {
        *self.presented.borrow_mut() = None;
        *self.page_paint.borrow_mut() = None;
        *self.held_body.borrow_mut() = None;
        *self.raw_handed.borrow_mut() = None;
        *self.view_asks.borrow_mut() = ViewAsks::default();
    }

    /// Clears what the pane recorded as handed to its preview page for its pager: the
    /// presentation, the match string, the raw-markup question and the asks of its view with the
    /// view last forwarded, so a preview page that comes back is handed each string again.
    fn drop_pager_records(&self) {
        *self.pager_handed.borrow_mut() = None;
        *self.pager_asks.borrow_mut() = ViewAsks::default();
        *self.pager_paint.borrow_mut() = None;
        *self.pager_raw_handed.borrow_mut() = None;
    }
}

/// One pane's raw SNAPSHOT join: what [`PaneInner::refresh_pane_state`]'s guarded
/// read phase produces, before its guard-free core calls turn it into a
/// [`PaneState`].
struct PaneJoin {
    /// The pane this join belongs to.
    id: PaneId,
    /// Its bound grid, for `WolfCore::pane_status`.
    grid: u64,
    /// Its bound Neovim window, for `WolfCore::full_width_for_win` and as the key
    /// `Snapshot::previews` and `Snapshot::in_place` were looked up under.
    win: i64,
    /// The page it hosts, from its `Snapshot::previews` or `Snapshot::in_place` entry, or
    /// `None` for a pane that hosts none.
    page: Option<HostedPage>,
    /// `page` joined to `preview_bodies` on `source_bufnr`, `None` for a pane that hosts no
    /// page and before core pushed a body.
    load: Option<PreviewLoad>,
    /// The session `Snapshot::win_buffers` binds to `win`, `None` for an editor pane.
    terminal: Option<TerminalId>,
}

/// One pane's per-wake state, carried from [`PaneInner::refresh_pane_state`]'s
/// read phase to its write-back phase.
///
/// One value rather than a five-tuple, because two of its fields are `Option`s of
/// unrelated types and a positional tuple of that shape is exactly where a page and
/// its load get swapped.
struct PaneState {
    /// The pane this state belongs to.
    id: PaneId,
    /// Its statusbar strings, from `WolfCore::pane_status` or
    /// [`preview_ui::preview_status`].
    status: PaneStatus,
    /// Its column-cap flag, from `WolfCore::full_width_for_win` or its page's
    /// [`HostedPage::full_width`].
    full_width: bool,
    /// The page it hosts, or `None` for a pane that hosts none.
    page: Option<HostedPage>,
    /// The `(source_bufnr, body_version, theme)` join for this wake, `None` for a pane that
    /// hosts no page, before core pushed a body, and for a pane with no theme yet.
    load: Option<PreviewLoad>,
    /// Its terminal session, or `None` for an editor pane or a pane that hosts a page.
    terminal: Option<TerminalId>,
}

/// A tab's cell and what the statusbar strip takes from it, its layout and its fonts, all in
/// device pixels, the unit of `statusbar_layout` here and of Cairo.
struct TabFont {
    /// The cell every grid, session, strip and page of the tab is sized in.
    metrics: Rc<CellMetrics>,
    /// The per-pane statusbar strip's vertical layout, from [`CellMetrics::size_px`].
    statusbar: StatusbarLayout,
    /// The strip's primary (filename) font at regular weight, for an INACTIVE pane.
    primary: pango::FontDescription,
    /// The strip's primary font at bold weight, for the ACTIVE pane.
    primary_bold: pango::FontDescription,
    /// The strip's secondary (path) font.
    secondary: pango::FontDescription,
}

impl TabFont {
    /// The strip's layout and fonts for `metrics`, in `ui_family` when the desktop names one.
    fn new(metrics: Rc<CellMetrics>, ui_family: Option<&str>) -> Self {
        let primary_px = metrics.size_px;
        let secondary_px = statusbar_layout::secondary_font_size(primary_px);
        let statusbar = statusbar_layout::statusbar_layout(
            primary_px,
            secondary_px,
            STATUSBAR_VERTICAL_PADDING,
            STATUSBAR_LINE_GAP,
        );
        Self {
            statusbar,
            primary: strip_font(&metrics.font, ui_family, primary_px, false),
            primary_bold: strip_font(&metrics.font, ui_family, primary_px, true),
            secondary: strip_font(&metrics.font, ui_family, secondary_px, false),
            metrics,
        }
    }
}

/// The pane view's shared, interior-mutable state. All access is on the single GTK
/// main thread, so `Cell`/`RefCell` (not a `Mutex`) suffices.
struct PaneInner {
    /// The per-pane widgets, keyed by [`PaneId`].
    panes: RefCell<HashMap<PaneId, PaneWidgets>>,
    /// The root container: a vertical box of `[pane_area expands][cmdline strip]`.
    container: gtk::Box,
    /// Hosts the nested `gtk::Paned`/`DrawingArea` tree (rebuilt from `published`).
    pane_area: gtk::Box,
    /// The one-row cmdline strip, painted from [`wolf_core::Snapshot::cmdline`].
    cmdline_area: gtk::DrawingArea,
    /// The message toast, an overlay surface sitting directly above the strip.
    ///
    /// An overlay child rather than a taller strip: the strip's height is
    /// subtracted from the pane area, so a strip that grew with its content would
    /// issue a `resize_grid` on every message and reflow the buffer under the
    /// reader. It takes pointer input, which is what consumes a scroll gesture
    /// landing on it instead of forwarding it into Neovim.
    toast_area: gtk::DrawingArea,
    /// The completion popup, an overlay surface anchored to a cell.
    ///
    /// `can_target(false)`: it accepts no input at all, since an indicator that never claimed
    /// to take any beats a control that visibly refuses it.
    pum_area: gtk::DrawingArea,
    /// The fill over a pane drag's drop target, a child of the tab page's `gtk::Overlay`
    /// placed in the `container`'s space, as the popup is, and shown only while a drag is over
    /// a target.
    /// `can_target(false)`, so it takes no pointer event from the panes under it.
    drop_area: gtk::DrawingArea,
    /// A pane drag's ghost of the dragged pane's title strip, a child of the tab page's
    /// `gtk::Overlay` above the fill, placed in the `container`'s space as the fill is and shown
    /// only while a pane is dragged.
    /// `can_target(false)`, so it takes no pointer event from the panes under it.
    ghost_area: gtk::DrawingArea,
    /// The pane the ghost copies, and where its strip's top-left corner lies in `ghost_area`;
    /// `None` while no ghost is shown.
    ghost: Cell<Option<(PaneId, (f64, f64))>>,
    /// How many lines back from the newest the toast is scrolled.
    toast_scroll: Cell<usize>,
    /// The toast's own carried sub-threshold scroll remainder.
    ///
    /// A bare [`ScrollAccumulator`] rather than a [`PaneScroll`]: the toast has no
    /// target grid, so `PaneScroll`'s reset-on-grid-change rule would have nothing
    /// to compare and a synthetic grid id would make it silently inert. The
    /// consequence is that nothing clears the carry — neither the prompt-answered
    /// branch of [`refresh_message_surfaces`], which zeroes `toast_scroll` and
    /// `toast_lines`, nor [`crate::cmdline_ui::carried_scroll`] — so a sub-threshold
    /// remainder left by one message counts toward the first step on the next. It is
    /// bounded by one threshold and self-correcting, which is why it is left alone.
    ///
    /// [`refresh_message_surfaces`]: PaneInner::refresh_message_surfaces
    toast_scroll_acc: Cell<ScrollAccumulator>,
    /// The toast's line count on the previous wake, for
    /// [`crate::cmdline_ui::carried_scroll`].
    toast_lines: Cell<usize>,
    /// Whether the previous wake's toast was an unanswered `confirm` prompt, for
    /// [`crate::cmdline_ui::prompt_answered`].
    toast_was_prompt: Cell<bool>,
    /// The completion popup's anchor to a cell of an edit-in-place page's grid and the page's
    /// answers for it ([`crate::page_presentation::CellAnchor`]), anchored nowhere while the
    /// popup is hidden or placed by the grid's own cells or the command line.
    cell_anchor: Cell<CellAnchor>,
    /// The last answer taken for the popup's cell with the active-range log on, the JSON
    /// [`crate::page_presentation::cell_reading_js`] answers, which the menu log writes; a failed
    /// ask's is `None`.
    menu_page: RefCell<Option<String>>,
    /// The tab's cell and the strip's layout and fonts made from it, which a font size command
    /// replaces ([`PaneHandle::change_font_size`]).
    font: RefCell<Rc<TabFont>>,
    /// The tab's [`TabFont`] at the cell the app launched with, which Reset Font Size returns to.
    launch: Rc<TabFont>,
    /// The desktop's UI family, read once per tab, which the strip's fonts take.
    ui_family: Option<String>,
    /// The live core, shared with the rest of the app.
    core: CoreCell,
    /// The pane layout this view last read from core ([`Self::read_layout`]): the tree and its
    /// weights, the drawer and its share, the active and the zoomed pane, and where a restore
    /// stands. A restart resets it, so the fresh Neovim's first layout reads as new.
    ///
    /// The drawer's pane is outside the tree, as core keeps it, but it IS an ordinary `panes`
    /// entry, which is what gives it a statusbar, a column cap, a grid resize and a paint with
    /// no drawer branch anywhere on those paths.
    published: RefCell<Arc<PaneLayout>>,
    /// The drawer's divider and its guard, while both an editor widget and a drawer are shown;
    /// set by [`Self::rebuild_pane_area`] and read by [`Self::apply_drawer_frame`].
    drawer_divider: RefCell<Option<(gtk::Paned, Rc<DividerGuard>)>>,
    /// The root of the restore [`PaneHandle::request_layout_rebuild`] handed core, as
    /// `wolf_core::app_state::restored_tab` rewrites it, kept until the restore leaves `Waiting`
    /// and its views are seeded ([`Self::seed_restored_views`]).
    restored_views: RefCell<Option<Node>>,
    /// Per terminal session, the pane that sized it last, for
    /// [`crate::terminal::geometry::sizer`].
    terminal_sizers: RefCell<BTreeMap<TerminalId, PaneId>>,
    /// Per terminal session, the size last sent through `resize_terminal`. The pointer paths
    /// read its cell pixels, which are what core divides a pointer position by.
    sent_terminal_sizes: RefCell<BTreeMap<TerminalId, TerminalSize>>,
    /// The session last reported focused through `terminal_focus`, if any.
    reported_focus: Cell<Option<TerminalId>>,
    /// Whether this tab is the selected tab of an active window: the `focused` of the last
    /// [`Self::sync_terminal_focus`]. Only the active pane of such a tab paints its terminal
    /// cursor in the frame's style.
    tab_focused: Cell<bool>,
    /// Whether this tab is its window's selected one, as its last refresh or a selection
    /// change set it. A tab that is not shows none of its sessions
    /// ([`Self::sync_terminal_shown`]). Starts `true`, so nothing is hidden before a tab's first
    /// refresh says otherwise.
    tab_selected: Cell<bool>,
    /// The test-only [`crate::terminal::SMOKE_TERMINAL_ENV`] program, waiting for the first wake with a pane
    /// ([`Self::open_pending_terminal`]).
    pending_terminal: RefCell<Option<TerminalCommand>>,
    /// The global grid size last sent through `WolfCore::resize`, so [`Self::resize_global`]
    /// sends one only when it changes.
    sent_global: Cell<Option<(u16, u16)>>,
    /// The pane area's size in cells last sent as `PaneOp::SetArea`, so
    /// [`Self::resize_global`] sends one only when it changes.
    sent_area: Cell<Option<(u16, u16)>>,
    /// The pane drag a press arms, by [`crate::pane_drag`]'s rules.
    pane_drag: Cell<PaneDrag>,
    /// The press a pane drag holds back, until it comes up as a click or the drag ends.
    held_press: Cell<Option<HeldPress>>,
    /// The thumb a press on a pane's scrollbar holds, until its release.
    held_thumb: Cell<Option<HeldThumb>>,
    /// The frame-clock tick that asks for a held thumb's row once a frame.
    scrollbar_drag_tick: Cell<Option<gtk::TickCallbackId>>,
    /// Whether the pointer is on a pane's scrollbar strip.
    scrollbar_hovered: Cell<bool>,
    /// When the panes' scrollbars last had activity, in `glib::monotonic_time` microseconds;
    /// `None` before any.
    scrollbar_active_at: Cell<Option<i64>>,
    /// The one-shot timer that starts the scrollbars' fade, armed by their last activity.
    scrollbar_fade_timer: Cell<Option<glib::SourceId>>,
    /// The frame-clock tick that repaints the panes while their scrollbars fade out.
    scrollbar_fade_tick: Cell<Option<gtk::TickCallbackId>>,
}

/// A pane [`PaneInner::readiness`] counts: its id, its grid and the size it last requested.
type ShownGrid = (PaneId, u64, Option<(u16, u16)>);

impl PaneInner {
    /// The tab's [`TabFont`], cloned out of its cell so that no borrow outlives the call.
    fn font(&self) -> Rc<TabFont> {
        self.font.borrow().clone()
    }

    /// The tab's cell.
    fn metrics(&self) -> Rc<CellMetrics> {
        self.font().metrics.clone()
    }

    /// The tab's font scale (`specs/preview.md#font-size`): its font size over the launch size.
    fn font_scale(&self) -> f64 {
        font_size_ui::scale(self.metrics().size_pt, self.launch.metrics.size_pt)
    }

    /// Makes `font` the tab's and lays the tab out at its cell at once, with no wake: the command
    /// line's height and each pane's floor, each page's zoom and root style, every grid and
    /// session size and the popups, then a redraw of every surface.
    fn apply_font(self: &Rc<Self>, font: Rc<TabFont>) {
        let cell_h = font.metrics.cell_h;
        *self.font.borrow_mut() = font;
        self.cmdline_area.set_content_height(strip_height(cell_h));
        let ids: Vec<PaneId> = self.panes.borrow().keys().copied().collect();
        for id in &ids {
            let area = self.panes.borrow().get(id).map(|p| p.area.clone());
            if let Some(area) = area {
                self.set_pane_floor(&area);
            }
        }
        for id in ids {
            self.apply_page_zoom(id);
            self.apply_preview_frame(id);
        }
        self.apply_drawer_frame();
        self.sync_pane_grids();
        self.resize_global();
        self.sync_terminal_sizes();
        // Re-asked at the new cell and zoom, at which a page draws its rows.
        self.clear_cell_anchor();
        self.refresh_message_surfaces();
        self.queue_redraw();
    }

    /// Gives `area` the content floor of one grid cell plus the strip and the gutters at the
    /// tab's cell. With `shrink-*-child(false)` no child starves, and a bare-cell floor could
    /// round a grid to nothing, reflowing its buffer to one column.
    fn set_pane_floor(&self, area: &gtk::DrawingArea) {
        let font = self.font();
        let (min_w, min_h) = editor_inset::min_pane_size(
            font.metrics.cell_w,
            font.metrics.cell_h,
            font.statusbar.height,
            EDITOR_PADDING_PX,
        );
        area.set_content_width(cell_floor(min_w));
        area.set_content_height(cell_floor(min_h));
    }

    /// Orchestrates a render wake: read the layout core published, refresh each pane's
    /// statusbar text, previews and grid sizes, then queue the redraws whose samples changed.
    fn on_render_wake(self: &Rc<Self>) {
        if self.core.borrow().is_none() {
            return;
        }
        // First: every later step reads the panes it binds, their grids, the active pane and the zoom.
        self.read_layout();
        // Before `refresh_pane_state`, so this very wake binds the session to its pane.
        self.open_pending_terminal();
        // After `read_layout`, the last step that can bind a grid, and before `queue_damaged`,
        // or this frame paints last wake's filename in a pane that just changed buffer.
        let state_start = frame_metrics::begin();
        self.refresh_pane_state();
        frame_metrics::end(Bucket::PaneState, state_start);
        // After `refresh_pane_state`, which fills `page` and `current_load`, and before
        // `sync_pane_grids`, so a web view attaches or goes before any resize against its frame.
        let prev_start = frame_metrics::begin();
        self.refresh_previews();
        frame_metrics::end(Bucket::PanePrev, prev_start);
        // Before `sync_pane_grids`: each wake re-derives this tab's drawer divider from its own
        // share, which a tab switch shows with no `max-position` notify here.
        self.apply_drawer_frame();
        // After `refresh_pane_state`, which caches the flag the cap depends on.
        self.sync_pane_grids();
        // After `sync_pane_grids`, so a grid it has just asked to resize does not count as settled.
        self.apply_pending_views();
        self.sync_terminal_sizes();
        // After `sync_pane_grids`, whose re-requested rect a grid-anchored popup reads; before
        // `queue_damaged`, since it decides whether either surface is on screen.
        self.refresh_message_surfaces();
        self.queue_damaged(false);
        self.sync_terminal_shown();
    }

    /// A wake that moved no snapshot generation and asked for no full pass, in the selected
    /// tab: sizes the sessions, re-reads the terminal panes' statusbars, and queues a redraw of
    /// each terminal pane whose frame or status moved.
    fn on_terminal_wake(&self) {
        if self.core.borrow().is_none() {
            return;
        }
        self.sync_terminal_sizes();
        self.refresh_terminal_status();
        self.queue_damaged(true);
    }

    /// Re-reads each bound terminal pane's statusbar strings into its cache, for the terminal
    /// pass: a rename moves no snapshot generation, so no full pass would read the new name.
    /// The `panes` borrow is dropped before the core borrow, as in
    /// [`Self::refresh_pane_state`], and no snapshot guard is held across `pane_status`.
    fn refresh_terminal_status(&self) {
        let targets: Vec<(PaneId, u64)> = {
            let panes = self.panes.borrow();
            panes
                .iter()
                .filter(|(_, p)| p.terminal.get().is_some())
                .filter_map(|(id, p)| p.grid.get().map(|grid| (*id, grid)))
                .collect()
        };
        if targets.is_empty() {
            return;
        }
        let statuses: Vec<(PaneId, PaneStatus)> = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            targets
                .into_iter()
                .map(|(id, grid)| (id, core.pane_status(grid)))
                .collect()
        };
        let panes = self.panes.borrow();
        for (id, status) in statuses {
            if let Some(p) = panes.get(&id) {
                *p.status.borrow_mut() = status;
            }
        }
    }

    /// Reads the layout core last published and, when its version moved, makes it this view's:
    /// binds the panes' widgets ([`Self::bind_widgets`]), seeds a restore's views
    /// ([`Self::seed_restored_views`]), and rebuilds the
    /// pane area when the tree's shape, the drawer or the zoom changed. Answers whether the
    /// layout changed.
    ///
    /// A layout whose weights alone changed keeps its widgets: a rebuild destroys every paned,
    /// the one a drag is moving included, and each paned re-derives its position from the
    /// published weights on its next `max-position` notify.
    fn read_layout(self: &Rc<Self>) -> bool {
        let Some(next) = self.core.borrow().as_ref().map(|core| core.pane_layout()) else {
            return false;
        };
        if next.version == self.published.borrow().version {
            return false;
        }
        let previous = self.published.replace(next.clone());
        self.bind_widgets(&next);
        self.seed_restored_views(&next);
        let reshaped = previous.drawer != next.drawer
            || previous.zoomed != next.zoomed
            || match (&previous.root, &next.root) {
                (Some(a), Some(b)) => !layout::same_shape(a, b),
                (a, b) => a.is_some() != b.is_some(),
            };
        if reshaped {
            self.rebuild_pane_area();
        }
        true
    }

    /// Brings `panes` into line with `layout`: drops the widgets of every pane it no longer
    /// holds, takes each held pane's grid from its binding, and makes
    /// widgets for each new pane. Core never rebinds a pane to another window, so a held pane's
    /// `win` stands.
    fn bind_widgets(self: &Rc<Self>, layout: &PaneLayout) {
        let gone: Vec<PaneId> = self
            .panes
            .borrow()
            .keys()
            .copied()
            .filter(|id| layout.pane(*id).is_none())
            .collect();
        if !gone.is_empty() {
            let mut panes = self.panes.borrow_mut();
            for id in &gone {
                panes.remove(id);
            }
        }
        let fresh: Vec<PaneBinding> = {
            let panes = self.panes.borrow();
            for binding in &layout.panes {
                // A grid that changed owes Neovim its size again.
                if let Some(p) = panes.get(&binding.id) {
                    if p.grid.replace(binding.grid) != binding.grid {
                        p.requested_grid.set(None);
                        p.grid_asked.set(false);
                    }
                }
            }
            layout
                .panes
                .iter()
                .filter(|b| !panes.contains_key(&b.id))
                .copied()
                .collect()
        };
        for binding in fresh {
            let area = self.make_pane_area(binding.id);
            self.panes.borrow_mut().insert(
                binding.id,
                PaneWidgets::new(binding.win, binding.grid, area),
            );
        }
    }

    /// Seeds each restored leaf's saved view once core's restore has left `Waiting`: its
    /// `pending_scroll` or `pending_view`, from the saved root [`Self::restored_views`] keeps.
    ///
    /// Nothing is seeded when the restore failed, or when the restored leaves do not number the
    /// saved root's (`wolf_core::saved_tab::restored_views`): a leaf Neovim could not make would
    /// shift the views onto the wrong panes.
    fn seed_restored_views(&self, layout: &PaneLayout) {
        if layout.restore == RestorePhase::Waiting {
            return;
        }
        let Some(saved) = self.restored_views.borrow_mut().take() else {
            return;
        };
        if layout.restore == RestorePhase::Failed {
            return;
        }
        let seeded = restored_views(&saved, &layout.leaves());
        let mut held = Vec::new();
        {
            let panes = self.panes.borrow();
            for (id, view) in &seeded {
                let Some(p) = panes.get(id) else {
                    continue;
                };
                match *view {
                    PaneView::Preview { scroll } => p.pending_scroll.set(Some(scroll)),
                    PaneView::Edit { cursor, top_line } => {
                        p.pending_view.set(Some(WindowCursor { cursor, top_line }));
                        held.push(*id);
                    }
                }
            }
        }
        if let Some(core) = self.core.borrow().as_ref() {
            for id in held {
                core.hold_view(id, true);
            }
        }
    }

    /// Reads core's layout after an operation sent outside a wake, and redraws when it changed.
    fn apply_layout(self: &Rc<Self>) {
        if self.read_layout() {
            self.queue_redraw();
        }
    }

    /// Sends `op` to core's pane model, then reads the layout it published.
    fn pane_op(self: &Rc<Self>, op: PaneOp) {
        if let Some(core) = self.core.borrow().as_ref() {
            core.pane_op(op);
        }
        self.apply_layout();
    }

    /// The active pane: the one keys go to, whose statusbar strip draws at full strength.
    fn active_pane(&self) -> Option<PaneId> {
        self.published.borrow().active
    }

    /// What the header bar's pane mode group reads of the active pane, with the snapshot's
    /// generation, every snapshot field read off one guard so that the reads describe one
    /// moment ([`PaneHandle::pane_mode_reads`]).
    fn pane_mode_reads(&self) -> Option<(pane_mode_ui::Reads, u64)> {
        let layout = Arc::clone(&self.published.borrow());
        let terminal = self.active_terminal().is_some();
        let core_ref = self.core.borrow();
        let core = core_ref.as_ref()?;
        let snap = core.read_snapshot();
        let active = layout.active.and_then(|id| layout.pane(id));
        let win = active.map(|pane| pane.win);
        let pane_path = win
            .and_then(|win| snap.win_buffers.get(&win))
            .and_then(|buffer| buffer.path.as_deref());
        let reads = pane_mode_ui::Reads {
            has_pane: active.is_some(),
            drawer: layout.drawer.is_some() && layout.drawer == layout.active,
            terminal,
            preview: win.is_some_and(|win| snap.previews.contains_key(&win)),
            edits_in_place: active.is_some_and(|pane| pane.edit_mode == Some(EditMode::InPlace)),
            current_is_panes: !snap.is_preview_active()
                && snap.current_file.as_deref() == pane_path,
            markdown: snap.is_markdown_active(),
        };
        Some((reads, snap.generation))
    }

    /// What the header bar's preview theme control shows of the active pane
    /// ([`PaneHandle::preview_theme_state`]).
    fn preview_theme_state(&self) -> preview_theme_ui::State {
        let layout = Arc::clone(&self.published.borrow());
        let active = layout.active;
        let pane_theme = active
            .and_then(|id| layout.pane(id))
            .and_then(|pane| pane.theme);
        let shows_page = active.is_some_and(|id| {
            self.panes
                .borrow()
                .get(&id)
                .is_some_and(|p| p.page.borrow().is_some())
        });
        preview_theme_ui::state(
            layout.themes(),
            pane_theme,
            layout.default_theme,
            shows_page,
        )
    }

    /// Whether core's restore of a saved tab still has panes to bind: its rebuild, or the
    /// drawer it reopened.
    fn restore_pending(&self) -> bool {
        matches!(
            self.published.borrow().restore,
            RestorePhase::Waiting | RestorePhase::AwaitingDrawer
        )
    }

    /// Reads every bound pane's statusbar strings, its column-cap flag and — for a
    /// pane that hosts a page — the page and the version of its pushed body, and caches
    /// all of them on the pane.
    ///
    /// **This is the only place `WolfCore::pane_status`, `full_width_for_win` and
    /// `display_path` are called**, but for the terminal pass's `pane_status` of a terminal
    /// pane in [`Self::refresh_terminal_status`], and the cache is what makes that possible:
    /// [`Self::read_pane`] holds a snapshot read guard while all
    /// three take `read_snapshot()` or `live_cwd()` again internally, and
    /// `shell.rs`'s borrow-discipline section records that a re-entrant read can
    /// deadlock behind a queued writer. All of them are RPC-free, and they cost at
    /// most two per bound pane per wake.
    ///
    /// An EDITOR pane takes `pane_status` + `full_width_for_win`. A PREVIEW pane
    /// takes `display_path` + [`preview_ui::preview_status`] and its cap from
    /// [`wolf_core::PreviewInfo::source_full_width`], and **`pane_status` is not called
    /// for it at all**: preview windows are omitted from `win_buffers` entirely, so core
    /// answers `[No Name]` for one. `full_width_for_win` is skipped for the same
    /// reason — its entry for a preview window describes the scratch buffer, not the
    /// source the pane is showing. An EDIT-IN-PLACE pane takes `pane_status`, as the edit
    /// pane it is, and its cap from [`wolf_core::InPlaceInfo::source_full_width`], the
    /// page's own flag.
    ///
    /// The full-width flag is per WINDOW and never per application, because
    /// `b:wolf_full_width` is a BUFFER variable reported per window: two panes side
    /// by side can legitimately differ, and one window's flag must never reframe
    /// another's.
    ///
    /// Two-phase: the `panes` borrow that collects the targets is dropped before the core
    /// borrow is taken, the ONE snapshot guard that joins `Snapshot::previews` and
    /// `Snapshot::in_place` to `Snapshot::preview_bodies` is bound to a local and dropped
    /// before any core call, and the core borrow is dropped before the results are written
    /// back.
    ///
    /// **The terminal drawer takes this path with NO branch of its own**, because it
    /// iterates `panes` and the drawer is an ordinary entry in it. That is how the
    /// drawer gets a statusbar — whatever [`mod@wolf_core::pane_status`] answers for
    /// its session — and how it gets the `b:wolf_full_width` flag that makes it span
    /// the window.
    fn refresh_pane_state(&self) {
        let targets: Vec<(PaneId, u64, i64)> = {
            let panes = self.panes.borrow();
            panes
                .iter()
                .filter_map(|(id, p)| p.grid.get().map(|g| (*id, g, p.win)))
                .collect()
        };
        if targets.is_empty() {
            return;
        }
        let themes: HashMap<PaneId, PreviewTheme> = {
            let layout = self.published.borrow();
            targets
                .iter()
                .filter_map(|(id, _, _)| layout.pane(*id).and_then(|b| b.theme).map(|t| (*id, t)))
                .collect()
        };
        let states: Vec<PaneState> = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            // Phase one: the snapshot join, under a guard dropped before the core calls below; `previews`
            // and `in_place` are keyed by `PaneWidgets::win`, so this is a lookup per pane.
            let joined: Vec<PaneJoin> = {
                let snap = core.read_snapshot();
                targets
                    .into_iter()
                    .map(|(id, grid, win)| {
                        let page = page_host::hosted_page(
                            snap.previews.get(&win),
                            snap.in_place.get(&win),
                        );
                        // A pane with no theme has no load yet, so its page waits for one.
                        let load = page.as_ref().and_then(|page| {
                            let body = snap.preview_bodies.get(&page.source_bufnr)?;
                            Some(PreviewLoad {
                                source_bufnr: page.source_bufnr,
                                body_version: body.version,
                                theme: *themes.get(&id)?,
                            })
                        });
                        PaneJoin {
                            id,
                            grid,
                            win,
                            page,
                            load,
                            terminal: snap.win_buffers.get(&win).and_then(|b| b.terminal),
                        }
                    })
                    .collect()
            };
            // Phase two: the core calls, with no guard held.
            joined
                .into_iter()
                .map(|j| {
                    let (status, full_width) = match &j.page {
                        Some(page) if page.kind == PageKind::Preview => {
                            let source = page.source_path.to_string_lossy().into_owned();
                            let display = core.display_path(&source);
                            (
                                preview_ui::preview_status(&source, &display),
                                page.full_width,
                            )
                        }
                        Some(page) => (core.pane_status(j.grid), page.full_width),
                        None => (core.pane_status(j.grid), core.full_width_for_win(j.win)),
                    };
                    PaneState {
                        id: j.id,
                        status,
                        full_width,
                        page: j.page,
                        load: j.load,
                        terminal: j.terminal,
                    }
                })
                .collect()
        };
        {
            let panes = self.panes.borrow();
            for state in states {
                if let Some(p) = panes.get(&state.id) {
                    *p.status.borrow_mut() = state.status;
                    p.full_width.set(state.full_width);
                    *p.page.borrow_mut() = state.page;
                    p.current_load.set(state.load);
                    if p.terminal.replace(state.terminal) != state.terminal {
                        p.canvas.borrow_mut().take();
                        p.grid_canvas.borrow_mut().take();
                    }
                }
            }
        }
    }

    /// This tab's input readiness for the test-only readiness file (see
    /// [`crate::ready_seam`]): the bound panes, how many of them Neovim has sized
    /// to what this pane view requested, and whether core's restore of a saved tab
    /// ([`Self::restore_pending`]) or a shown pane's restored view is pending.
    ///
    /// While zoomed only the shown pane counts: a hidden pane is never allocated, so it never
    /// requests a grid, and a launch that restores a zoom would otherwise never be ready.
    fn readiness(&self) -> ready_seam::PaneReadiness {
        let shown = self.shown_grids();
        let view_pending = {
            let panes = self.panes.borrow();
            shown.iter().any(|(id, _, _)| {
                panes
                    .get(id)
                    .is_some_and(|p| p.pending_view.get().is_some())
            })
        };
        let layout_pending = self.restore_pending() || view_pending;
        ready_seam::PaneReadiness {
            bound: shown.len(),
            sized: self.settled_count(&shown),
            layout_pending,
        }
    }

    /// The panes [`Self::readiness`] counts, each with its grid and requested size: every
    /// pane with a grid, or only the one a zoom shows alone.
    fn shown_grids(&self) -> Vec<ShownGrid> {
        let panes = self.panes.borrow();
        let bound_ids: Vec<PaneId> = panes.keys().copied().collect();
        let alone = layout::shown_alone(self.published.borrow().zoomed, &bound_ids);
        panes
            .iter()
            .filter(|(id, _)| alone.is_none_or(|a| a == **id))
            .filter_map(|(id, p)| p.grid.get().map(|grid| (*id, grid, p.requested_grid.get())))
            .collect()
    }

    /// How many of `shown` ([`Self::shown_grids`]) Neovim has sized to the requested size.
    ///
    /// Called with the pane-map borrow released; it takes only the core borrow.
    fn settled_count(&self, shown: &[ShownGrid]) -> usize {
        let core_ref = self.core.borrow();
        core_ref.as_ref().map_or(0, |core| {
            let snap = core.read_snapshot();
            shown
                .iter()
                .filter(|(_, grid, requested)| {
                    ready_seam::grid_settled(*requested, snap.grid(*grid).map(|g| (g.cols, g.rows)))
                })
                .count()
        })
    }

    /// Applies each shown pane's restored view again through `WolfCore::set_window_cursor`,
    /// once, when this tab has settled: core's restore has no pane left to bind, and
    /// every pane [`Self::readiness`] counts, at least one, is sized as it requested.
    ///
    /// The rebuild applies the saved views at Neovim's own window size. Sizing each grid
    /// afterwards re-scrolls a window under `splitkeep=cursor`, so the saved top line holds
    /// only once the view is applied again after the last resize. A pane a zoom hides keeps
    /// its view until it is shown and settled. A later resize re-scrolls by Neovim's rule.
    fn apply_pending_views(&self) {
        let any_waiting = self
            .panes
            .borrow()
            .values()
            .any(|p| p.pending_view.get().is_some());
        if !any_waiting || self.restore_pending() {
            return;
        }
        let shown = self.shown_grids();
        if shown.is_empty() || self.settled_count(&shown) != shown.len() {
            return;
        }
        let views: Vec<(PaneId, i64, WindowCursor)> = {
            let panes = self.panes.borrow();
            shown
                .iter()
                .filter_map(|(id, _, _)| {
                    let p = panes.get(id)?;
                    Some((*id, p.win, p.pending_view.take()?))
                })
                .collect()
        };
        if let Some(core) = self.core.borrow().as_ref() {
            for (id, win, view) in views {
                core.set_window_cursor(win, view);
                core.hold_view(id, false);
            }
        }
    }

    /// Re-applies this tab's published drawer share to its drawer divider, if one is built. A
    /// no-op when no drawer is bound, which is the overwhelmingly common case.
    ///
    /// The divider's own `max-position` handler covers an allocation change while the
    /// tab is shown, but a background tab's divider is not allocated, and its first wake
    /// after a switch re-derives the divider from the share core kept.
    fn apply_drawer_frame(&self) {
        // Its own statement: the borrow must be gone before `set_position` re-enters the handlers.
        let divider = self.drawer_divider.borrow().clone();
        let Some((paned, guard)) = divider else {
            return;
        };
        let share = DrawerShare::restored(self.published.borrow().drawer_share);
        reapply_drawer_divider(&paned, &guard, share);
    }

    /// The column cap this pane's grid is measured against, for a window whose
    /// buffer carries `full_width`.
    ///
    /// The flag comes from the pane's own cached `full_width`, never from a global:
    /// `b:wolf_full_width` is a buffer variable reported per window, so two panes
    /// side by side can legitimately disagree.
    fn pane_cap(&self, full_width: bool) -> ColumnCap {
        editor_inset::column_cap(full_width, self.metrics().cell_w)
    }

    /// The Neovim grid size for a pane allocated `width` x `height` device pixels,
    /// once its statusbar strip and its four padding gutters are removed and `cap`
    /// is applied.
    ///
    /// The one place a PANE's allocation becomes a grid size. `geometry::grid_size_for`
    /// is still reachable and still correct — [`Self::resize_global`] uses it — but a
    /// pane must never call it directly, or the grid it asks Neovim for is the size of
    /// the whole `DrawingArea` and the bottom rows land under the neighbouring pane.
    fn pane_grid_size(&self, width: i32, height: i32, cap: ColumnCap) -> (u16, u16) {
        let font = self.font();
        editor_inset::grid_size_for_pane(
            width,
            height,
            font.statusbar.height,
            EDITOR_PADDING_PX,
            font.metrics.cell_h,
            cap,
        )
    }

    /// The pane-local rectangle the grid paints into, for a pane of `width` x
    /// `height` device pixels under `cap`.
    ///
    /// The paint path has its allocation handed to it by the draw func; the pointer
    /// paths read it off the widget through [`Self::pane_grid_rect`]. Both derive
    /// the rect fresh rather than caching it: the allocation moves with every
    /// divider drag and window resize, and a stale rect would offset every click by
    /// the difference.
    fn pane_grid_rect_for(&self, width: f64, height: f64, cap: ColumnCap) -> GridRect {
        let strip = self.font().statusbar.height;
        editor_inset::grid_rect(width, height, strip, EDITOR_PADDING_PX, cap)
    }

    /// The pane-local rectangle `area`'s grid paints into, from its CURRENT
    /// allocation and under `cap`.
    fn pane_grid_rect(&self, area: &gtk::DrawingArea, cap: ColumnCap) -> GridRect {
        self.pane_grid_rect_for(f64::from(area.width()), f64::from(area.height()), cap)
    }

    /// The `(grid, cols, rows)` pane `pane_id` owes Neovim, or `None` when the size
    /// it last asked for is still current or the pane shows an edit-in-place page, whose grid
    /// takes the page's answer instead ([`PaneInner::on_page_grid`]).
    ///
    /// **It RECORDS the returned size as requested**, so a caller that drops the
    /// answer cannot cause the same request to be produced again on the next wake.
    /// The comparison is against `requested_grid` and never against the snapshot's
    /// live grid: `resize_grid` is fire-and-forget and Neovim answers on a later
    /// flush, so comparing against the snapshot would re-request on every wake until
    /// it caught up.
    fn pending_resize(&self, pane_id: PaneId, width: i32, height: i32) -> Option<(u64, u16, u16)> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let panes = self.panes.borrow();
        let p = panes.get(&pane_id)?;
        let grid = p.grid.get()?;
        if p.page.borrow().as_ref().map(|page| page.kind) == Some(PageKind::EditInPlace) {
            return None;
        }
        let size = self.pane_grid_size(width, height, self.pane_cap(p.full_width.get()));
        if p.requested_grid.get() == Some(size) {
            return None;
        }
        p.requested_grid.set(Some(size));
        Some((grid, size.0, size.1))
    }

    /// Re-requests every bound pane's grid size, but that of a pane showing an edit-in-place
    /// page, which [`Self::pending_resize`] leaves to the page's answer.
    ///
    /// **This is what makes the full-width toggle take effect.** Lifting the cap
    /// changes a pane's COLUMN COUNT while its widget allocation holds still, so
    /// `connect_resize` never fires for it and nothing else in this file would ever
    /// tell Neovim. [`Self::pending_resize`]'s `requested_grid` comparison is what
    /// keeps this from issuing a resize per wake in the overwhelmingly common case
    /// where nothing moved.
    ///
    /// **This is also what sizes the terminal drawer's grid, with no branch for it**,
    /// since it iterates `panes`. That is not a convenience: an outer `resize`
    /// re-divides only the grids the front-end has NOT sized itself, so a drawer left
    /// unsized would keep Neovim's own third-of-`&lines` split and drift away from
    /// its GTK strip on the first window resize.
    fn sync_pane_grids(&self) {
        let ids: Vec<PaneId> = self.panes.borrow().keys().copied().collect();
        for id in ids {
            let alloc = self
                .panes
                .borrow()
                .get(&id)
                .map(|p| (p.area.width(), p.area.height()));
            let Some((w, h)) = alloc else {
                continue;
            };
            if let Some((grid, cols, rows)) = self.pending_resize(id, w, h) {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.resize_grid(grid, cols, rows);
                }
            }
        }
    }

    /// Builds a pane's `DrawingArea`, wiring its draw func (paint its grid + cursor),
    /// resize (per-grid + global resize), and the three pointer controllers.
    ///
    /// The area is deliberately NOT `focusable`: it is destroyed whenever its Neovim
    /// window closes, and a destroyed focus widget leaves the toplevel with none —
    /// see this module's "Focus" section and `notes/wolf-gnome/window-structure.md`.
    fn make_pane_area(self: &Rc<Self>, pane_id: PaneId) -> gtk::DrawingArea {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .vexpand(true)
            .build();
        self.set_pane_floor(&area);

        {
            let weak = Rc::downgrade(self);
            area.set_draw_func(move |area, cr, w, h| {
                if let Some(inner) = weak.upgrade() {
                    let size = (f64::from(w), f64::from(h));
                    inner.draw_pane(cr, pane_id, size, f64::from(area.scale_factor()));
                }
            });
        }
        {
            let weak = Rc::downgrade(self);
            area.connect_resize(move |_area, w, h| {
                if let Some(inner) = weak.upgrade() {
                    inner.on_pane_resize(pane_id, w, h);
                }
            });
        }
        // One `GestureDrag` for press, drag and release: its implicit grab delivers past the pane edge,
        // unlike `EventControllerMotion`. See notes/crates/wolf-gnome/src/pane_view.rs.md#one-drag-gesture
        {
            let weak = Rc::downgrade(self);
            let gesture = gtk::GestureDrag::new();
            // Every button: a terminal pane forwards three. `on_pane_press` keeps an editor pane
            // primary-only, and `mouse::mouse_input` refuses other buttons too.
            gesture.set_button(0);
            {
                let weak = weak.clone();
                gesture.connect_drag_begin(move |g, x, y| {
                    if let Some(inner) = weak.upgrade() {
                        inner.on_pane_press(pane_id, x, y, g);
                    }
                });
            }
            {
                let weak = weak.clone();
                gesture.connect_drag_update(move |g, off_x, off_y| {
                    if let Some(inner) = weak.upgrade() {
                        inner.on_pane_drag(pane_id, off_x, off_y, g);
                    }
                });
            }
            {
                // GTK cancels the sequence when a rebuild unparents the area, and on another
                // button's press, which `drag-end` follows with no button.
                let weak = weak.clone();
                gesture.connect_cancel(move |_g, _sequence| {
                    if let Some(inner) = weak.upgrade() {
                        inner.cancel_pane_drag();
                        if inner.end_scrollbar_drag() {
                            inner.scrollbar_activity();
                        }
                    }
                });
            }
            gesture.connect_drag_end(move |g, off_x, off_y| {
                if let Some(inner) = weak.upgrade() {
                    inner.on_pane_release(pane_id, off_x, off_y, g);
                }
            });
            area.add_controller(gesture);
        }

        // `VERTICAL` alone: no `DISCRETE` (keeps accumulation in the testable `mouse` seam), no
        // `BOTH_AXES` or `KINETIC` (neither is handled). It always stops propagation: no ancestor scrolls.
        {
            let weak = Rc::downgrade(self);
            let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
            scroll.connect_scroll(move |controller, _dx, dy| {
                if let Some(inner) = weak.upgrade() {
                    let state = controller.current_event_state();
                    inner.on_pane_scroll(pane_id, dy, controller.unit(), state);
                }
                glib::Propagation::Stop
            });
            area.add_controller(scroll);
        }

        // Position recording and the scrollbar's hover: `scroll` carries no coordinates. Not for drag,
        // since it stops at the widget edge, which the gesture above avoids.
        {
            let weak = Rc::downgrade(self);
            let motion = gtk::EventControllerMotion::new();
            {
                let weak = weak.clone();
                motion.connect_motion(move |c, x, y| {
                    if let Some(inner) = weak.upgrade() {
                        inner.record_pointer(pane_id, x, y, c.current_event_state());
                    }
                });
            }
            {
                let weak = weak.clone();
                motion.connect_enter(move |c, x, y| {
                    if let Some(inner) = weak.upgrade() {
                        inner.record_pointer(pane_id, x, y, c.current_event_state());
                    }
                });
            }
            motion.connect_leave(move |_| {
                if let Some(inner) = weak.upgrade() {
                    inner.hover_scrollbar(pane_id, None);
                }
            });
            area.add_controller(motion);
        }

        area
    }

    /// Handles a pane area resize: resize the pane's own grid, re-frame a page's
    /// web view, then resize the global grid.
    fn on_pane_resize(&self, pane_id: PaneId, width: i32, height: i32) {
        if let Some((grid, cols, rows)) = self.pending_resize(pane_id, width, height) {
            if let Some(core) = self.core.borrow().as_ref() {
                core.resize_grid(grid, cols, rows);
            }
        }
        // Re-framed here as well as on the wake: margins are absolute pixels, and a divider drag that
        // keeps the cell-rounded grid size issues no `resize_grid`, so no wake follows it.
        self.apply_preview_frame(pane_id);
        self.resize_global();
    }

    /// Resizes the outer/global grid (grid 1) to the full editor area, so the
    /// cmdline spans the width and nvim's overall layout tracks the window, and tells core's
    /// pane model the pane area's size in cells (`PaneOp::SetArea`), which a divider drag keeps
    /// its smallest pane in.
    ///
    /// The editor area's height is [`Self::container`]'s, never the pane area's plus the command
    /// line's: GTK allocates the command line after the pane area, whose panes' resizes call
    /// this, so the command line still holds its last height here, and 0 at launch.
    ///
    /// **Deliberately the un-inset [`grid_size_for`], not
    /// [`Self::pane_grid_size`].** Grid 1 is not a pane: it covers the whole editor
    /// area, so with N panes there is no single statusbar strip to subtract and no
    /// one set of padding gutters. Under `ext_multigrid` every window grid is sized
    /// independently by `resize_grid`, which makes this size advisory (`&columns` /
    /// `&lines`), so the bare division is both the status quo and the only
    /// arithmetically meaningful answer here. A reader who greps `grid_size_for`,
    /// finds three call sites and sees two changed is looking at this one.
    ///
    /// Each is sent only when it changed since the last ([`Self::sent_global`],
    /// [`Self::sent_area`]), so a divider drag, which resizes panes but not the pane area,
    /// sends neither.
    fn resize_global(&self) {
        let width = self.pane_area.width();
        let area_height = self.pane_area.height();
        let height = self.container.height();
        if width <= 0 || area_height <= 0 {
            return;
        }
        let cell = self.metrics();
        let global = grid_size_for(width, height, cell.cell_w, cell.cell_h);
        let area = grid_size_for(width, area_height, cell.cell_w, cell.cell_h);
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        if self.sent_global.replace(Some(global)) != Some(global) {
            core.resize(global.0, global.1);
        }
        if self.sent_area.replace(Some(area)) != Some(area) {
            core.pane_op(PaneOp::SetArea {
                cols: area.0,
                rows: area.1,
            });
        }
    }

    /// Click-to-focus: makes the clicked pane active through core's `PaneOp::Focus`, which
    /// moves Neovim to its window and holds the pane active until Neovim reports the move
    /// (`specs/pane-model.md#focus`), and parks GTK keyboard focus on the PERSISTENT cmdline
    /// strip.
    ///
    /// Reached from an area's primary press ([`Self::press_pane`]) and from a press in
    /// a page, a preview's or an edit-in-place pane's, through the web view's click gesture that
    /// [`Self::sync_preview_view`] connects.
    ///
    /// The GTK focus target is deliberately the cmdline strip and NOT the pane's own
    /// `DrawingArea`. Pane areas are ephemeral — the view drops one as soon as core's layout
    /// drops its pane — and GTK does not hand focus back when the focus
    /// widget is destroyed, so the toplevel is left with no focus widget and
    /// window-level key dispatch dies outright (keys stop reaching BOTH nvim and the
    /// `wolf-gnome` chord controller). Focusing the strip instead is the same
    /// focus-return contract [`PaneHandle::cmdline_widget`] already gives the picker
    /// and the file tree, and it still pulls focus out of the sidebar list on a
    /// click. See `notes/wolf-gnome/window-structure.md`.
    fn on_pane_clicked(self: &Rc<Self>, pane_id: PaneId) {
        if let Some(core) = self.core.borrow().as_ref() {
            core.pane_op(PaneOp::Focus(pane_id));
        }
        self.apply_layout();
        self.cmdline_area.grab_focus();
    }

    /// Rebuilds `pane_area`'s child widget tree from the published layout,
    /// REUSING each pane's `DrawingArea` by id (so bound grids are preserved).
    ///
    /// `pane_area`'s child is the editor tree alone or, while a drawer is bound, a
    /// vertical `gtk::Paned` of the editor tree over the drawer strip
    /// ([`build_drawer_paned`]). The unparent loop below needs no drawer case — the drawer
    /// is an ordinary `panes` entry, so its host is detached with every other — but
    /// the RE-parenting does, because [`build_layout_widget`] walks the tree and the
    /// drawer is deliberately not in it.
    ///
    /// The pane `DrawingArea`s survive (they are only detached and re-parented),
    /// but every inner `gtk::Paned` `divider::build_chain` created is DESTROYED here, on
    /// every call — and a `GtkPaned` is `focusable` by default
    /// (`gtk_paned_init` calls `gtk_widget_set_focusable (…, TRUE)`, GTK 4.22.4
    /// `gtk/gtkpaned.c:1510`). So a divider that held GTK focus would be destroyed
    /// with no focus-return, which is the SAME wedge the pane areas' missing
    /// `focusable(true)` prevents structurally. Hence the guard below: if focus is
    /// anywhere inside `pane_area` when the teardown starts, it is parked on the
    /// persistent `cmdline_area` afterwards. See this module's "Focus" section and
    /// `notes/wolf-gnome/window-structure.md`.
    fn rebuild_pane_area(&self) {
        // Must be sampled BEFORE anything is unparented: once the focus widget is
        // gone the root reports no focus at all and there is nothing left to test.
        let had_focus = self.focus_inside_pane_area();
        // Before the teardown: a `GtkPaned` disposed AFTER the re-parenting below unparents the
        // children it still names, which would take the editor's host back out of `pane_area`.
        *self.drawer_divider.borrow_mut() = None;

        // Detach every pane host for reinsertion. The host, not the area: unparenting the area leaves a
        // page's web view on a host no longer in the tree.
        {
            let panes = self.panes.borrow();
            for p in panes.values() {
                if p.host.parent().is_some() {
                    p.host.unparent();
                }
            }
        }
        while let Some(child) = self.pane_area.first_child() {
            self.pane_area.remove(&child);
        }
        {
            let published = self.published.borrow().clone();
            let panes = self.panes.borrow();
            let bound: Vec<PaneId> = panes.keys().copied().collect();
            let alone = layout::shown_alone(published.zoomed, &bound).and_then(|id| panes.get(&id));
            let divider = if let Some(zoomed) = alone {
                // No paned while zoomed: none can send a resize, and the unzoom rebuild derives
                // every position afresh from the published weights and share.
                self.pane_area.append(&zoomed.host);
                None
            } else {
                let ctx = BuildCtx {
                    panes: &panes,
                    core: &self.core,
                };
                let editor = published
                    .root
                    .as_ref()
                    .and_then(|root| build_layout_widget(root, &ctx, &[]));
                if let Some(widget) = &editor {
                    widget.set_hexpand(true);
                    widget.set_vexpand(true);
                }
                // The one place the widget tree knows the drawer: the end child of a paned under the tree.
                let host = published
                    .drawer
                    .and_then(|id| panes.get(&id))
                    .map(|p| p.host.clone().upcast::<gtk::Widget>());
                match (editor, host) {
                    (Some(editor), Some(host)) => {
                        let (paned, guard) = build_drawer_paned(&editor, &host, &self.core);
                        self.pane_area.append(&paned);
                        Some((paned, guard))
                    }
                    // A drawer host alone is the transient before the first editor pane.
                    (Some(widget), None) | (None, Some(widget)) => {
                        self.pane_area.append(&widget);
                        None
                    }
                    (None, None) => None,
                }
            };
            *self.drawer_divider.borrow_mut() = divider;
        }

        // AFTER the rebuild, so the strip is focused against the settled tree.
        if had_focus {
            self.cmdline_area.grab_focus();
        }
        // A zoom or a drawer bind changes what the pane area shows with no wake to follow.
        self.sync_terminal_shown();
    }

    /// Resets the pane view to its pre-first-pane state after a SUCCESSFUL in-place
    /// Neovim restart, so the fresh Neovim's first published pane gets a new drawing area.
    /// See [`PaneHandle::reset_after_restart`] for why this is load-bearing rather
    /// than cosmetic.
    fn reset_after_restart(&self) {
        self.end_scrollbar_drag();
        self.scrollbar_hovered.set(false);
        // Before the panes go: core rescans the file tree on a terminal's focus loss.
        self.sync_terminal_focus(false);
        self.terminal_sizers.borrow_mut().clear();
        self.sent_terminal_sizes.borrow_mut().clear();
        // Forgotten, so the fresh Neovim's first layout reads as new.
        self.published.replace(Arc::new(PaneLayout::default()));
        self.panes.borrow_mut().clear();
        // Forgotten, so the fresh Neovim gets its size. `restored_views` stays: core keeps a
        // saved tab still waiting to be rebuilt.
        self.sent_global.set(None);
        self.sent_area.set(None);
        // Tears everything down and builds nothing, through `rebuild_pane_area`'s own focus guard;
        // reusing it rather than open-coding teardown keeps the focus-wedge fix through a restart.
        self.rebuild_pane_area();
    }

    /// Whether the toplevel's focus widget is `pane_area` itself or anything under
    /// it — i.e. whether [`Self::rebuild_pane_area`]'s teardown is about to destroy
    /// the focus widget.
    ///
    /// `false` when the widget is not yet rooted (no window), which is the case for
    /// the very first rebuild, and `false` in the normal steady state: nothing under
    /// `pane_area` is focusable by wolf-gnome's own doing. It is the `gtk::Paned`
    /// dividers that make this reachable at all.
    fn focus_inside_pane_area(&self) -> bool {
        let Some(root) = self.pane_area.root() else {
            return false;
        };
        let Some(focus) = root.focus() else {
            return false;
        };
        focus.is_ancestor(&self.pane_area) || &focus == self.pane_area.upcast_ref::<gtk::Widget>()
    }
}

/// A handle to the built pane view, used by the app to place its widget, feed it
/// render wakes, and obtain the cmdline strip (the focus-return target for the
/// picker/tree).
#[derive(Clone)]
pub struct PaneHandle {
    inner: Rc<PaneInner>,
}

impl PaneHandle {
    /// Returns the pane view's root widget (the vertical box of pane area + cmdline
    /// strip), the child of the tab page's `gtk::Overlay`.
    #[must_use]
    pub fn widget(&self) -> gtk::Widget {
        self.inner.container.clone().upcast::<gtk::Widget>()
    }

    /// Returns the cmdline strip drawing area. It is a focusable widget in the
    /// editor region, handed to the picker/tree as their focus-return target so keys
    /// keep bubbling to the window-level controller after they close.
    #[must_use]
    pub fn cmdline_widget(&self) -> gtk::DrawingArea {
        self.inner.cmdline_area.clone()
    }

    /// The message toast surface, a child of the tab page's `gtk::Overlay`.
    ///
    /// An overlay child rather than a taller strip, because the strip's height is
    /// subtracted from the pane area: a strip that grew with its content would issue
    /// a `resize_grid` on every message.
    #[must_use]
    pub fn toast_widget(&self) -> gtk::DrawingArea {
        self.inner.toast_area.clone()
    }

    /// The completion popup surface, a child of the tab page's `gtk::Overlay`.
    #[must_use]
    pub fn pum_widget(&self) -> gtk::DrawingArea {
        self.inner.pum_area.clone()
    }

    /// The fill over a pane drag's drop target, a child of the tab page's `gtk::Overlay` below
    /// the empty state, the toast and the popup.
    #[must_use]
    pub fn drop_widget(&self) -> gtk::DrawingArea {
        self.inner.drop_area.clone()
    }

    /// A pane drag's ghost of the dragged pane's title strip, a child of the tab page's
    /// `gtk::Overlay` above the fill and below the empty state, the toast and the popup.
    #[must_use]
    pub fn ghost_widget(&self) -> gtk::DrawingArea {
        self.inner.ghost_area.clone()
    }

    /// Reacts to a render wake (see [`PaneInner::on_render_wake`]).
    pub fn on_render_wake(&self) {
        // `pane.wake`: once per refreshed tab, also reached from launch and restart, so its count may
        // exceed `wake.tabs`'s. See `frame_stats`'s count identities.
        let _guard = frame_metrics::scope(Bucket::PaneWake);
        self.inner.on_render_wake();
    }

    /// Reacts to a wake that runs only the terminal panes
    /// ([`crate::wake_pass::WakePass::Terminals`]): sizes the sessions, re-reads the terminal
    /// panes' statusbars, and redraws each terminal pane whose frame or status moved, and
    /// nothing else.
    pub fn on_terminal_wake(&self) {
        self.inner.on_terminal_wake();
    }

    /// Records whether this tab is its window's selected one, marking its sessions shown or
    /// not when that changed.
    pub fn set_tab_selected(&self, selected: bool) {
        if self.inner.tab_selected.replace(selected) != selected {
            self.inner.sync_terminal_shown();
        }
    }

    /// Keeps the root saved tab `saved` restores as, for [`PaneInner::seed_restored_views`], and
    /// hands the tab to core's pane model through [`restore_saved_tab`], which rebuilds it on the
    /// first sync with one pane bound.
    ///
    /// Called from `tab_view::TabsHandle::open_tab` before `present()`, with the
    /// tab carried on that tab's `state_seam::TabPlan`.
    pub fn request_layout_rebuild(&self, saved: &TabContent) {
        *self.inner.restored_views.borrow_mut() = wolf_core::app_state::restored_tab(saved).root;
        restore_saved_tab(&self.inner.core, saved);
    }

    /// This tab's input readiness for the test-only readiness file (see
    /// [`PaneInner::readiness`]).
    #[must_use]
    pub fn readiness(&self) -> ready_seam::PaneReadiness {
        self.inner.readiness()
    }

    /// The terminal session the active pane shows, or `None` when it is an editor pane:
    /// where this tab's keys, committed text, Copy and Paste go.
    #[must_use]
    pub fn active_terminal(&self) -> Option<TerminalId> {
        self.inner.active_terminal()
    }

    /// What the header bar's pane mode group reads of this tab's active pane, with the
    /// snapshot's generation at the read, or `None` with no core: the layout this view last read,
    /// its terminal panes, the snapshot's previews and Neovim's current-file report, with no
    /// request to core.
    #[must_use]
    pub fn pane_mode_reads(&self) -> Option<(pane_mode_ui::Reads, u64)> {
        self.inner.pane_mode_reads()
    }

    /// What the header bar's preview theme control shows of this tab's active pane: its theme,
    /// else the default, from the layout this view last read, enabled while the pane hosts a
    /// page by the snapshot this view's panes were last refreshed from, with no request to core.
    #[must_use]
    pub fn preview_theme_state(&self) -> preview_theme_ui::State {
        self.inner.preview_theme_state()
    }

    /// The `target_win` Preview (`prefer` [`OtherSide::Right`]) or Edit
    /// ([`OtherSide::Left`]) in Another Pane passes to core, as `WolfCore::other_pane_window`
    /// answers it from core's pane tree. `Some(0)` asks core to split, and `None` is a no-op:
    /// the active pane is not an editor pane of the tree.
    #[must_use]
    pub fn other_pane_target(&self, prefer: OtherSide) -> Option<i64> {
        self.inner.core.borrow().as_ref()?.other_pane_window(prefer)
    }

    /// Reports terminal focus through `terminal_focus`: the active pane's session holds it
    /// while `focused`, and a change reports the loss before the gain. The same focus picks
    /// which terminal pane paints its cursor in the frame's style; every other one is hollow.
    /// It also decides whether an edit-in-place page is presented as focused.
    pub fn sync_terminal_focus(&self, focused: bool) {
        self.inner.sync_terminal_focus(focused);
    }

    /// Asks the first wake with a pane to show a new session running `command` in the
    /// active pane's window. The [`crate::terminal::SMOKE_TERMINAL_ENV`] hook's only entry.
    pub fn request_terminal(&self, command: TerminalCommand) {
        *self.inner.pending_terminal.borrow_mut() = Some(command);
    }

    /// Resets the pane view to its pre-first-pane state after a SUCCESSFUL in-place
    /// Neovim restart ([`crate::shell::AppShell`] calls this from its restart
    /// orchestration). The next render wake binds the first pane core publishes against the
    /// FRESH nvim's window/grid.
    ///
    /// ## Why this is load-bearing, not cosmetic — the grid-size argument
    ///
    /// `WolfCore::restart_nvim` re-attaches the fresh nvim with
    /// `NvimConfig::initial_cols`/`initial_rows` — 80x24 for `wolf-gnome`
    /// ([`crate::app`]'s `INITIAL_COLS`/`INITIAL_ROWS`). The live pane is a very
    /// different size (45x14 cells in the cage smoke's window), and the ONLY thing
    /// that ever tells the core otherwise is a `::resize` on a pane
    /// `DrawingArea`, which GTK emits only when a widget's allocation CHANGES.
    /// After a restart the old `DrawingArea` is still there at exactly the same
    /// size, so no `::resize` fires — and the fresh nvim would keep an 80x24 grid
    /// inside a 45x14 pane for the rest of the session, rendering the editor at
    /// the wrong size with no way back.
    ///
    /// Destroying the old area and letting [`PaneInner::bind_widgets`] make a new one
    /// for the fresh Neovim's first pane means GTK allocates a FRESH widget (whose recorded size
    /// starts at 0x0), which necessarily emits `::resize` ->
    /// [`PaneInner::on_pane_resize`] -> `resize_grid` + `resize_global`. That
    /// chain is what re-establishes the correct grid size, and it is exactly what
    /// `nvim_crash_recovers_and_reopens_the_file_under_cage`'s
    /// `winwidth`/`winheight` equality assertion discriminates — deleting this
    /// call turns those dimensions into the config's 80x24 while every OCR term
    /// still passes, because the buffer text is simply drawn at the top-left of an
    /// over-large grid.
    ///
    /// ## Known limitations
    ///
    /// - The pane TOPOLOGY is not restored ACROSS A CRASH RESTART — only the
    ///   Tier-1 file set is, and core's pane model puts the terminal splits and the drawer
    ///   back (`specs/pane-model.md#after-a-neovim-restart`). Do not confuse this with the
    ///   QUIT/RELAUNCH case, which this module's "Layout restore" section DOES restore
    ///   from the saved tab core writes: that path reads a saved tree out of the store
    ///   at launch, whereas an in-place restart has no saved tree to read. Restoring the
    ///   split layout (and cursor/scroll position) across a RESTART remains out of scope.
    pub fn reset_after_restart(&self) {
        self.inner.reset_after_restart();
    }

    /// Zoom Pane: core's `PaneOp::ToggleZoom`, which shows the active pane alone over this
    /// tab's pane area, or restores the whole layout. The other panes stay bound and live, and
    /// the tree's weights and the drawer's share are untouched.
    pub fn toggle_zoom(&self) {
        self.inner.pane_op(PaneOp::ToggleZoom);
    }

    /// Sets the active pane's preview theme to `theme` and makes it the default: core's
    /// `PaneOp::SetTheme`, which does nothing for a pane that shows no page.
    pub fn set_preview_theme(&self, theme: PreviewTheme) {
        if let Some(pane) = self.inner.active_pane() {
            self.inner.pane_op(PaneOp::SetTheme { pane, theme });
        }
    }

    /// Toggle Terminal on this tab: core's `PaneOp::ToggleDrawer`, which opens, focuses or hides
    /// the drawer.
    pub fn toggle_terminal(&self) {
        self.inner.pane_op(PaneOp::ToggleDrawer);
    }

    /// Runs `script` in the page of this tab's active pane and writes its answer to stderr, for the
    /// test-only [`crate::coordinator::SMOKE_PAGE_SCRIPT_ACTION`]
    /// ([`PaneInner::run_smoke_page_script`]).
    pub fn run_smoke_page_script(&self, script: &str) {
        self.inner.run_smoke_page_script(script);
    }

    /// Edit in Place on this tab's core, as the free `edit_in_place` runs it, then reads the
    /// layout core published.
    pub fn edit_in_place(&self) {
        edit_in_place(&self.inner.core);
        self.inner.apply_layout();
    }

    /// Hands `path`, a file opened from outside Wolf, to this tab's core
    /// (`WolfCore::place_file`), which places it by `specs/cli-and-file-open.md` §5.2 now or on
    /// a later sync. `path` is in [`wolf_core::OpenTarget::File`]'s form; a missing file opens
    /// as a new buffer. `wait`, a `wolf --wait` for it, goes to this tab's core once the file is
    /// placed. The caller wakes the tab.
    pub fn open_file(&self, path: PathBuf, wait: Option<OpenWait>) {
        if let Some(core) = self.inner.core.borrow().as_ref() {
            core.place_file(path, None, wait);
        }
        self.inner.apply_layout();
    }

    /// Whether this tab's terminal drawer is its active pane.
    #[must_use]
    pub fn drawer_is_active(&self) -> bool {
        let published = self.inner.published.borrow();
        published.drawer.is_some() && published.drawer == published.active
    }

    /// Steps this tab's font size by `change`, by [`font_size_ui::next_size`] from its size and
    /// the launch size, and lays the tab out at the cell `config`'s family and line height take
    /// at the new size ([`PaneInner::apply_font`]). A step at a bound does nothing.
    pub fn change_font_size(&self, change: FontSizeChange, config: &WolfConfig) {
        let current = self.inner.metrics().size_pt;
        let launch = self.inner.launch.metrics.size_pt;
        let Some(next) = font_size_ui::next_size(change, current, launch) else {
            return;
        };
        let font = if change == FontSizeChange::Reset {
            self.inner.launch.clone()
        } else {
            let metrics = Rc::new(app::measure_metrics(config, next));
            Rc::new(TabFont::new(metrics, self.inner.ui_family.as_deref()))
        };
        self.inner.apply_font(font);
    }

    /// Hands `path`, chosen in the picker, the sidebar or the open dialog, to this tab's core
    /// as [`PaneHandle::open_file`] does a file with no wait, opening it at `at` when given.
    /// The caller wakes the tab.
    pub fn open_picked(&self, path: PathBuf, at: Option<(u64, u64)>) {
        if let Some(core) = self.inner.core.borrow().as_ref() {
            core.place_file(path, at, None);
        }
        self.inner.apply_layout();
    }
}

/// Builds the pane view (container, pane area host, cmdline strip) at `metrics`, the cell the app
/// launched with, and returns a [`PaneHandle`]. No panes exist until a wake reads a layout core
/// published with one.
#[must_use]
pub fn build(core: &CoreCell, metrics: &Rc<CellMetrics>) -> PaneHandle {
    let cmdline_area = gtk::DrawingArea::builder()
        .hexpand(true)
        .vexpand(false)
        .focusable(true)
        .build();
    cmdline_area.set_content_height(strip_height(metrics.cell_h));

    // Both surfaces size to their content each wake and start hidden; `halign`/`valign` keep them at
    // measured size, as filling would make the toast's pointer target the whole window.
    let toast_area = gtk::DrawingArea::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::End)
        .visible(false)
        .build();
    let pum_area = gtk::DrawingArea::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::End)
        .visible(false)
        .can_target(false)
        .build();
    let drop_area = gtk::DrawingArea::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .visible(false)
        .can_target(false)
        .build();
    let ghost_area = gtk::DrawingArea::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .visible(false)
        .can_target(false)
        .build();

    let pane_area = gtk::Box::new(gtk::Orientation::Vertical, 0);
    pane_area.set_hexpand(true);
    pane_area.set_vexpand(true);

    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    container.append(&pane_area);
    container.append(&cmdline_area);

    // Read once per tab, so a `gtk-font-name` change reaches new tabs. With no display, both
    // `gtk::Settings::default()` and `ui_font_family` are None and the strip takes the cell's family.
    let ui_family = ui_font_family(
        gtk::Settings::default()
            .and_then(|s| s.gtk_font_name())
            .as_deref(),
    );
    let launch = Rc::new(TabFont::new(metrics.clone(), ui_family.as_deref()));

    let inner = Rc::new(PaneInner {
        panes: RefCell::new(HashMap::new()),
        container,
        pane_area,
        cmdline_area: cmdline_area.clone(),
        toast_area: toast_area.clone(),
        pum_area: pum_area.clone(),
        drop_area: drop_area.clone(),
        ghost_area: ghost_area.clone(),
        ghost: Cell::new(None),
        toast_scroll: Cell::new(0),
        toast_scroll_acc: Cell::new(ScrollAccumulator::new()),
        toast_lines: Cell::new(0),
        toast_was_prompt: Cell::new(false),
        cell_anchor: Cell::new(CellAnchor::default()),
        menu_page: RefCell::new(None),
        font: RefCell::new(launch.clone()),
        launch,
        ui_family,
        core: core.clone(),
        published: RefCell::new(Arc::new(PaneLayout::default())),
        drawer_divider: RefCell::new(None),
        restored_views: RefCell::new(None),
        terminal_sizers: RefCell::new(BTreeMap::new()),
        sent_terminal_sizes: RefCell::new(BTreeMap::new()),
        reported_focus: Cell::new(None),
        tab_focused: Cell::new(false),
        tab_selected: Cell::new(true),
        pending_terminal: RefCell::new(None),
        sent_global: Cell::new(None),
        sent_area: Cell::new(None),
        pane_drag: Cell::new(PaneDrag::new()),
        held_press: Cell::new(None),
        held_thumb: Cell::new(None),
        scrollbar_drag_tick: Cell::new(None),
        scrollbar_hovered: Cell::new(false),
        scrollbar_active_at: Cell::new(None),
        scrollbar_fade_timer: Cell::new(None),
        scrollbar_fade_tick: Cell::new(None),
    });

    {
        let weak = Rc::downgrade(&inner);
        cmdline_area.set_draw_func(move |_area, cr, w, _h| {
            if let Some(inner) = weak.upgrade() {
                inner.draw_cmdline(cr, f64::from(w));
            }
        });
    }
    {
        let weak = Rc::downgrade(&inner);
        toast_area.set_draw_func(move |_area, cr, w, h| {
            if let Some(inner) = weak.upgrade() {
                inner.draw_toast(cr, f64::from(w), f64::from(h));
            }
        });
    }
    {
        let weak = Rc::downgrade(&inner);
        pum_area.set_draw_func(move |_area, cr, w, h| {
            if let Some(inner) = weak.upgrade() {
                inner.draw_pum(cr, f64::from(w), f64::from(h));
            }
        });
    }
    {
        // Always stops propagation: a gesture on the toast must not reach core, where
        // `InputEvent::is_toast_dismissing` would clear the message being read.
        let weak = Rc::downgrade(&inner);
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        scroll.connect_scroll(move |controller, _dx, dy| {
            if let Some(inner) = weak.upgrade() {
                inner.scroll_toast(dy, controller.unit());
            }
            glib::Propagation::Stop
        });
        toast_area.add_controller(scroll);
    }
    drop_area.set_draw_func(|_area, cr, w, h| {
        drag::paint_drop_fill(cr, f64::from(w), f64::from(h));
    });
    {
        let weak = Rc::downgrade(&inner);
        ghost_area.set_draw_func(move |_area, cr, _w, _h| {
            if let Some(inner) = weak.upgrade() {
                inner.draw_ghost(cr);
            }
        });
    }
    {
        // Capture phase, around the strip an armed press focuses: Escape cancels a pane drag before
        // the window's own key controller forwards it to Neovim.
        let weak = Rc::downgrade(&inner);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_keys, keyval, _keycode, _state| {
            let taken = weak
                .upgrade()
                .is_some_and(|inner| inner.cancel_pane_drag_on_key(keyval));
            if taken {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        inner.container.add_controller(keys);
    }

    PaneHandle { inner }
}

/// Edit in Place on the tab whose core `core` holds, through its `edit_in_place`: core makes the
/// active pane edit in place, a plain edit pane on Markdown where it stands and a preview pane once
/// it edits its source (`specs/pane-model.md#the-edit-in-place-command`). Answers whether it
/// changed a pane, false once the core is gone.
pub fn edit_in_place(core: &CoreCell) -> bool {
    core.borrow()
        .as_ref()
        .is_some_and(|core| core.edit_in_place())
}

/// Hands saved tab `saved` to the core `core` holds through its `restore_panes`, as saved and
/// never as `wolf_core::app_state::restored_tab` rewrites it, since core reads each edit pane's
/// saved mode before it rewrites the tab itself (`specs/pane-model.md#restoring-a-saved-tab`).
/// Does nothing once the core is gone.
pub fn restore_saved_tab(core: &CoreCell, saved: &TabContent) {
    if let Some(core) = core.borrow().as_ref() {
        core.restore_panes(saved);
    }
}

/// Ceils a pane dimension (px) to at least one pixel, as a content-size floor under
/// a non-shrinking paned child. Fed from [`editor_inset::min_pane_size`], so the
/// floor covers the statusbar strip and the padding gutters as well as the cell.
fn cell_floor(cell_px: f64) -> i32 {
    let v = cell_px.ceil().clamp(1.0, f64::from(i32::MAX));
    #[allow(
        clippy::cast_possible_truncation,
        reason = "v is clamped to [1, i32::MAX] and ceil'd, so the cast is exact and in range"
    )]
    {
        v as i32
    }
}

/// Hands `uri` to the platform's URI launcher — the desktop portal on a session
/// that has one, `xdg-open`'s equivalent otherwise — and on failure says why through
/// [`crate::refusal::refuse`].
///
/// [`PaneInner::on_preview_link`] hands it an `http`, `https` or `mailto` link a user
/// clicked inside a page (`wolf_core::preview::link::PreviewLink::OpenExternally`).
///
/// `what` names the action in the reported line. The launch is ASYNCHRONOUS: `launch` returns as soon as
/// the request is made, and the callback carries the portal's answer, so nothing on
/// this path blocks the GTK main thread.
///
/// `parent` is the toplevel the portal parents its chooser on; `None` is legal and
/// only costs the dialog its parent window. `core` is the cell of the tab the user acted
/// in, whose toast shows the failure; the callback holds it as a `Weak`, so a tab closed
/// before the portal answers is not kept alive.
pub(crate) fn launch_uri(parent: Option<&gtk::Window>, uri: &str, what: &str, core: &CoreCell) {
    let launcher = gtk::UriLauncher::new(uri);
    // Owned before the closure, because the callback outlives this frame.
    let uri = uri.to_string();
    let what = what.to_string();
    let core = Rc::downgrade(core);
    launcher.launch(parent, gio::Cancellable::NONE, move |result| {
        if let Err(err) = result {
            refusal::refuse(
                core.upgrade().as_ref(),
                &format!("{what} launch failed for {uri}: {err}"),
            );
        }
    });
}

/// Rounds a device-pixel extent up to the `i32` GTK sizing calls take.
fn px(v: f64) -> i32 {
    let v = if v.is_finite() { v } else { 0.0 };
    let v = v.ceil().clamp(0.0, f64::from(i32::MAX));
    #[allow(
        clippy::cast_possible_truncation,
        reason = "v is clamped to [0, i32::MAX] and ceil'd, so the cast is exact and in range"
    )]
    {
        v as i32
    }
}

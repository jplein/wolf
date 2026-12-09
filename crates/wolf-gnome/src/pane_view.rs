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
//! Every split, close, focus, zoom, drawer toggle, divider drag and placed file goes to core as
//! an operation, and one sent outside a wake reads the layout at once
//! ([`PaneInner::apply_layout`]).
//!
//! ## Layout persistence
//!
//! This module is both halves of the pane-layout persistence path:
//!
//! - **Save.** [`PaneHandle::layout_snapshot`] walks the published tree and resolves
//!   each leaf out of the snapshot's WINDOW-KEYED maps — `Snapshot::previews`, then
//!   `Snapshot::win_buffers` — by the pane's own Neovim window handle
//!   ([`PaneInner::leaf_contents`]), and encodes the result via
//!   [`crate::pane_layout::encode_with_views`], with each leaf's last captured view,
//!   the zoomed and active panes as references, and the drawer. It is called from
//!   [`crate::persistence`] for EVERY tab on every render wake and at
//!   `close-request`. [`PaneHandle::snapshot_readiness`] supplies the two counts
//!   `state_seam::may_snapshot` gates on, so a snapshot taken before the first
//!   pane binds can never wipe a good save.
//!
//!   The paths and the topology come from one snapshot read of the tab's own Neovim,
//!   so a BACKGROUND tab is gathered live rather than last-known-good. Cursors, top
//!   lines and scrolls are the views [`PaneHandle::capture_viewports`] and a focus
//!   change captured. A leaf whose window is in neither map refuses the whole tab's
//!   gather ([`crate::pane_layout::LayoutGather::Refuse`]), and the tab then
//!   contributes its cached tab.
//! - **Restore.** [`PaneHandle::request_layout_rebuild`] hands the saved tab to
//!   `WolfCore::restore_panes` at launch. Core's pane model rebuilds it against the tab's
//!   own Neovim on a later sync and applies the saved focus, zoom and drawer
//!   (`specs/pane-model.md#restoring-a-saved-tab`). Once the published `restore` phase
//!   leaves `Waiting`, [`PaneInner::seed_restored_views`] seeds each leaf's saved view, and
//!   [`PaneInner::apply_pending_views`] applies each edit pane's view again once the tab's
//!   shown grids have settled.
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
use wolf_core::{
    OpenWait, OtherSide, PaneBinding, PaneLayout, PaneOp, PaneStatus, PreviewInfo, RestorePhase,
    TerminalCommand, TerminalId, WindowCursor, WolfCore,
};

use crate::drawer::DrawerShare;
use crate::editor_inset::{self, ColumnCap, GridRect, EDITOR_PADDING_PX};
use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::grid_canvas::GridCanvas;
use crate::layout::{self, PaneId};
use crate::mouse::{PaneScroll, ScrollAccumulator};
use crate::pane_layout::{self, LiveLayout, PaneView};
use crate::preview_coalescer::PreviewCoalescer;
use crate::preview_ui::{self, AppLoads, PreviewLoad};
use crate::ready_seam;
use crate::refusal;
use crate::state_seam;
use crate::statusbar_layout::{
    self, StatusbarLayout, STATUSBAR_LINE_GAP, STATUSBAR_VERTICAL_PADDING,
};
use crate::tab_view::CoreCell;
use crate::terminal::canvas::TerminalCanvas;
use crate::terminal::geometry::TerminalSize;
use crate::{grid_size_for, CellMetrics};

mod cmdline;
mod divider;
mod paint;
mod pointer;
mod preview;
mod statusbar_font;
mod terminal;

use cmdline::strip_height;
use divider::{
    build_drawer_paned, build_layout_widget, reapply_drawer_divider, BuildCtx, DividerGuard,
};
use paint::PaneSample;
use statusbar_font::{strip_font, ui_font_family};

/// Divisor to convert an 8-bit color channel (0–255) to Cairo's 0.0–1.0 range.
const RGB_MAX: f64 = 255.0;

/// The widgets and pointer state bound to one pane: its Neovim window handle, its
/// grid (pending until `win_pos` is observed), its host overlay and drawing area
/// (both reused across rebuilds by id), the per-pane mouse/scroll bookkeeping, the
/// statusbar text cached on the last wake, and — for a preview pane — its bound
/// source, its web view and what that view was last loaded from.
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
    /// only overlay child is the preview `web` view, when there is one.
    ///
    /// **This — not `area` — is what the `gtk::Paned` tree parents**, which is what
    /// keeps a web view attached across every split, close and divider drag: a
    /// rebuild re-parents the host, and the view is the host's child rather than the
    /// tree's. Unparenting it instead would cost a WebProcess respawn and a fresh
    /// cold load (~255 ms from the call) on every layout change.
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
    /// wake by [`PaneInner::refresh_pane_state`].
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
    /// This pane's [`PreviewInfo`] when it is a preview pane, `None` when it is an
    /// ordinary editor pane. Filled once per wake by
    /// [`PaneInner::refresh_pane_state`] from `Snapshot::previews`, keyed by this
    /// pane's own `win`.
    ///
    /// It is the ONE per-pane preview predicate: the statusbar source,
    /// [`PaneInner::draw_pane`]'s grid skip, the persisted leaf's `preview` flag and
    /// [`PaneInner::sync_preview_view`]'s create/remove decision all read it, so a
    /// pane cannot be a preview for one of them and an editor for another.
    preview: RefCell<Option<PreviewInfo>>,
    /// This pane's web view, created when it first becomes a preview and dropped
    /// when it stops being one ([`PaneInner::sync_preview_view`]).
    ///
    /// Lazily rather than eagerly: a `WebView` spawns its own WebProcess, and N of
    /// them at launch would move every existing cage smoke's timing budget.
    web: RefCell<Option<webkit6::WebView>>,
    /// The `(source_bufnr, source_tick)` pair this pane's view was last loaded from,
    /// for [`preview_ui::needs_reload`]. `None` for a view that has never been
    /// loaded, and cleared with the view itself.
    loaded: Cell<Option<PreviewLoad>>,
    /// The join of `Snapshot::previews` and `Snapshot::markdown_ticks` for THIS
    /// wake, filled beside `preview` by [`PaneInner::refresh_pane_state`] and
    /// compared against `loaded` by [`PaneInner::any_preview_due`] and
    /// [`PaneInner::run_preview_render_pass`].
    ///
    /// Cached rather than re-read where it is used, so the one function that issues
    /// the BLOCKING `render_preview` holds no snapshot guard at all — the strongest
    /// form of the rule the rest of this file follows by keeping its guards short.
    current_load: Cell<Option<PreviewLoad>>,
    /// The byte offset of `</head>` in the document last loaded into this pane's
    /// view, or `0` when no document has been loaded into it.
    ///
    /// `0` is an unambiguous sentinel: a rendered preview always opens with a
    /// `<!doctype html><html><head>` prologue, so a real `</head>` can never sit at
    /// offset 0. See [`PaneInner::load_preview_document`] for what it guards.
    head_len: Cell<usize>,
    /// The root style ([`crate::preview_width::root_style`]) the view's page carries or was last
    /// sent, or empty for none. It belongs to the view and is cleared beside `head_len`.
    root_style: RefCell<String>,
    /// The loads [`PaneInner::load_preview_document`] handed the view that WebKit has not yet
    /// asked about, which its `decide-policy` handler admits. It belongs to the view and is
    /// cleared with it.
    app_loads: RefCell<AppLoads>,
    /// The fragment a CROSS-FILE link click asked to scroll to, waiting for the
    /// linked document's `LoadEvent::Finished` edge.
    ///
    /// It belongs to the VIEW, not to the pane — cleared beside `loaded` and
    /// `head_len` when the view goes — because a fragment held for a document that no
    /// longer exists would be applied to whatever loads next.
    ///
    /// A successful `preview_file` writes this slot UNCONDITIONALLY, to `Some` or to
    /// `None` ([`PaneInner::on_preview_link`]). Writing it only for a `Some` leaves a
    /// stale fragment behind: click a cross-file link carrying `#a`, then before the
    /// render lands click another carrying none, and the second file scrolls to the
    /// first file's anchor.
    pending_fragment: RefCell<Option<String>>,
    /// The scroll fraction the view's page last reported through
    /// [`preview_ui::SCROLL_REPORT_JS`], or `None` before its first report. It belongs to
    /// the view and is cleared with `loaded`.
    reported_scroll: Cell<Option<f64>>,
    /// A restored preview's saved scroll, waiting for its page's `LoadEvent::Finished`
    /// edge ([`PaneInner::on_preview_load_finished`]). While it waits, a capture keeps
    /// the seeded view rather than the top-of-page scroll the page reports at load.
    pending_scroll: Cell<Option<f64>>,
    /// A restored edit pane's saved view, waiting for its tab's shown grids to settle
    /// ([`PaneInner::apply_pending_views`]). While it waits, a capture keeps the seeded
    /// view rather than the top line Neovim re-scrolled the window to.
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
            preview: RefCell::new(None),
            web: RefCell::new(None),
            loaded: Cell::new(None),
            current_load: Cell::new(None),
            head_len: Cell::new(0),
            root_style: RefCell::new(String::new()),
            app_loads: RefCell::new(AppLoads::default()),
            pending_fragment: RefCell::new(None),
            reported_scroll: Cell::new(None),
            pending_scroll: Cell::new(None),
            pending_view: Cell::new(None),
            terminal: Cell::new(None),
            canvas: RefCell::new(None),
            grid_canvas: RefCell::new(None),
            painted: RefCell::new(None),
            drag_terminal: Cell::new(None),
        }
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
    /// `Snapshot::previews` was looked up under.
    win: i64,
    /// Its `Snapshot::previews` entry, or `None` for an editor pane.
    preview: Option<PreviewInfo>,
    /// `previews` joined to `markdown_ticks` on `source_bufnr`, `None` for an editor
    /// pane.
    load: Option<PreviewLoad>,
    /// The session `Snapshot::win_buffers` binds to `win`, `None` for an editor pane.
    terminal: Option<TerminalId>,
}

/// One pane's per-wake state, carried from [`PaneInner::refresh_pane_state`]'s
/// read phase to its write-back phase.
///
/// One value rather than a five-tuple, because two of its fields are `Option`s of
/// unrelated types and a positional tuple of that shape is exactly where a preview's
/// info and a preview's load get swapped.
struct PaneState {
    /// The pane this state belongs to.
    id: PaneId,
    /// Its statusbar strings, from `WolfCore::pane_status` or
    /// [`preview_ui::preview_status`].
    status: PaneStatus,
    /// Its column-cap flag, from `WolfCore::full_width_for_win` or
    /// [`PreviewInfo::source_full_width`].
    full_width: bool,
    /// Its bound preview source, or `None` for an editor pane.
    preview: Option<PreviewInfo>,
    /// The `(source_bufnr, source_tick)` join for this wake, `None` for an editor
    /// pane.
    load: Option<PreviewLoad>,
    /// Its terminal session, or `None` for an editor or preview pane.
    terminal: Option<TerminalId>,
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
    /// `can_target(false)`: it accepts no input at all, for the reason
    /// [`crate::scrollbar`] gives — an indicator that never claimed to take any
    /// beats a control that visibly refuses it.
    pum_area: gtk::DrawingArea,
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
    /// Shared cell metrics (measured once in `app.rs`).
    metrics: Rc<CellMetrics>,
    /// The per-pane statusbar strip's vertical layout, in device pixels.
    ///
    /// Measured ONCE in [`build`] from `metrics.size_px`. The metrics never change
    /// for the life of the process, so the strip is not re-derived per frame.
    statusbar: StatusbarLayout,
    /// The strip's primary (filename) font at regular weight, for an INACTIVE pane.
    statusbar_primary: pango::FontDescription,
    /// The strip's primary font at bold weight, for the ACTIVE pane.
    statusbar_primary_bold: pango::FontDescription,
    /// The strip's secondary (path) font.
    statusbar_secondary: pango::FontDescription,
    /// The live core, shared with the rest of the app.
    core: Rc<RefCell<Option<WolfCore>>>,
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
    /// The last captured view of each tree leaf, which the gather writes into the saved
    /// tree ([`pane_layout::encode_with_views`]).
    ///
    /// Written only at `specs/application-state.md` §4's capture moments
    /// ([`Self::capture_view`]) and seeded at restore, never on every wake, so a save
    /// writes the view of the last capture. A restart clears it and captures nothing.
    views: RefCell<HashMap<PaneId, PaneView>>,
    /// The saved root of the restore [`PaneHandle::request_layout_rebuild`] handed core, kept
    /// until the restore leaves `Waiting` and its views are seeded
    /// ([`Self::seed_restored_views`]).
    restored_views: RefCell<Option<Node>>,
    /// The trailing-render state machine behind the Markdown preview
    /// ([`PaneInner::request_preview_render`]).
    ///
    /// One per TAB, never per pane. `panes` loses each pane core's layout drops and is
    /// cleared by [`PaneInner::reset_after_restart`], so a coalescer living on a
    /// `PaneWidgets` would lose a burst's pending edge exactly when a layout change landed
    /// mid-burst —
    /// and the rule is about the user's typing, which is not per pane. `RefCell`
    /// mirrors `tree_view::TreeInner::coalescer`.
    preview_coalescer: RefCell<PreviewCoalescer>,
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
}

/// A pane [`PaneInner::readiness`] counts: its id, its grid and the size it last requested.
type ShownGrid = (PaneId, u64, Option<(u16, u16)>);

impl PaneInner {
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
        // After `refresh_pane_state`, which fills `preview` and `current_load`, and before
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
    /// tab: sizes the sessions and queues a redraw of each terminal pane whose frame moved.
    fn on_terminal_wake(&self) {
        if self.core.borrow().is_none() {
            return;
        }
        self.sync_terminal_sizes();
        self.queue_damaged(true);
    }

    /// Reads the layout core last published and, when its version moved, makes it this view's:
    /// binds the panes' widgets ([`Self::bind_widgets`]), seeds a restore's views
    /// ([`Self::seed_restored_views`]), captures the view of a pane focus left, and rebuilds the
    /// pane area when the tree's shape, the drawer or the zoom changed. Answers whether the
    /// layout changed.
    ///
    /// A layout whose weights alone changed keeps its widgets: a rebuild destroys every paned,
    /// the one a drag is moving included, and each paned re-derives its position from the
    /// published weights on its next `max-position` notify.
    fn read_layout(self: &Rc<Self>) -> bool {
        let Some(next) = self.core.borrow().as_ref().map(WolfCore::pane_layout) else {
            return false;
        };
        if next.version == self.published.borrow().version {
            return false;
        }
        let previous = self.published.replace(next.clone());
        self.bind_widgets(&next);
        self.seed_restored_views(&next);
        if let Some(left) = previous.active.filter(|p| Some(*p) != next.active) {
            self.capture_view(left);
        }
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

    /// Brings `panes` into line with `layout`: drops the widgets, and the captured view, of
    /// every pane it no longer holds, takes each held pane's grid from its binding, and makes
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
            self.views.borrow_mut().retain(|id, _| !gone.contains(id));
        }
        let fresh: Vec<PaneBinding> = {
            let panes = self.panes.borrow();
            for binding in &layout.panes {
                // A grid that changed owes Neovim its size again.
                if let Some(p) = panes.get(&binding.id) {
                    if p.grid.replace(binding.grid) != binding.grid {
                        p.requested_grid.set(None);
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
    /// `pending_scroll` or `pending_view`, and [`Self::views`], from the saved root
    /// [`Self::restored_views`] keeps.
    ///
    /// Nothing is seeded when the restore failed, or when the restored leaves do not number the
    /// saved root's ([`pane_layout::leaf_count`]): a leaf Neovim could not make would shift the
    /// views onto the wrong panes.
    fn seed_restored_views(&self, layout: &PaneLayout) {
        if layout.restore == RestorePhase::Waiting {
            return;
        }
        let Some(saved) = self.restored_views.borrow_mut().take() else {
            return;
        };
        let leaves = layout.leaves();
        if layout.restore == RestorePhase::Failed || pane_layout::leaf_count(&saved) != leaves.len()
        {
            return;
        }
        let seeded = pane_layout::saved_views(&saved, &leaves);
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
                    }
                }
            }
        }
        *self.views.borrow_mut() = seeded;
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

    /// Whether core's restore of a saved tab still has panes to bind: its rebuild, or the
    /// drawer it reopened.
    fn restore_pending(&self) -> bool {
        matches!(
            self.published.borrow().restore,
            RestorePhase::Waiting | RestorePhase::AwaitingDrawer
        )
    }

    /// Reads every bound pane's statusbar strings, its column-cap flag and — for a
    /// preview pane — its bound source and that source's `changedtick`, and caches
    /// all of them on the pane.
    ///
    /// **This is the only place `WolfCore::pane_status`, `full_width_for_win` and
    /// `display_path` are called**, and the cache is what makes that possible:
    /// [`Self::read_pane`] holds a snapshot read guard while all
    /// three take `read_snapshot()` or `live_cwd()` again internally, and
    /// `shell.rs`'s borrow-discipline section records that a re-entrant read can
    /// deadlock behind a queued writer. All of them are RPC-free, and they cost
    /// exactly two per bound pane per wake — the same budget [`Self::layout_snapshot`]
    /// spends, since that reads this cache rather than calling again.
    ///
    /// An EDITOR pane takes `pane_status` + `full_width_for_win`. A PREVIEW pane
    /// takes `display_path` + [`preview_ui::preview_status`] and its cap from
    /// [`PreviewInfo::source_full_width`], and **`pane_status` is not called for it
    /// at all**: preview windows are omitted from `win_buffers` entirely, so core
    /// answers `[No Name]` for one. `full_width_for_win` is skipped for the same
    /// reason — its entry for a preview window describes the scratch buffer, not the
    /// source the pane is showing.
    ///
    /// The full-width flag is per WINDOW and never per application, because
    /// `b:wolf_full_width` is a BUFFER variable reported per window: two panes side
    /// by side can legitimately differ, and one window's flag must never reframe
    /// another's.
    ///
    /// Two-phase, like [`Self::layout_snapshot`]: the `panes` borrow that collects
    /// the targets is dropped before the core borrow is taken, the ONE snapshot
    /// guard that joins `Snapshot::previews` to `Snapshot::markdown_ticks` is bound
    /// to a local and dropped before any core call, and the core borrow is dropped
    /// before the results are written back.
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
        let states: Vec<PaneState> = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            // Phase one: the snapshot join, under a guard dropped before the core calls below; `previews`
            // is keyed by `PaneWidgets::win`, so this is a lookup per pane.
            let joined: Vec<PaneJoin> = {
                let snap = core.read_snapshot();
                targets
                    .into_iter()
                    .map(|(id, grid, win)| {
                        let preview = snap.previews.get(&win).cloned();
                        let load = preview.as_ref().map(|info| PreviewLoad {
                            source_bufnr: info.source_bufnr,
                            // A source nvim has not reported a tick for yet reads 0, a real
                            // key, so the pair still changes when the first tick arrives.
                            source_tick: snap
                                .markdown_ticks
                                .get(&info.source_bufnr)
                                .copied()
                                .unwrap_or(0),
                        });
                        PaneJoin {
                            id,
                            grid,
                            win,
                            preview,
                            load,
                            terminal: snap.win_buffers.get(&win).and_then(|b| b.terminal),
                        }
                    })
                    .collect()
            };
            // Phase two: the core calls, with no guard held.
            joined
                .into_iter()
                .map(|j| match j.preview {
                    Some(info) => {
                        let source = info.source_path.to_string_lossy().into_owned();
                        let display = core.display_path(&source);
                        PaneState {
                            id: j.id,
                            status: preview_ui::preview_status(&source, &display),
                            full_width: info.source_full_width,
                            preview: Some(info),
                            load: j.load,
                            terminal: j.terminal,
                        }
                    }
                    None => PaneState {
                        id: j.id,
                        status: core.pane_status(j.grid),
                        full_width: core.full_width_for_win(j.win),
                        preview: None,
                        load: None,
                        terminal: j.terminal,
                    },
                })
                .collect()
        };
        {
            let panes = self.panes.borrow();
            for state in states {
                if let Some(p) = panes.get(&state.id) {
                    *p.status.borrow_mut() = state.status;
                    p.full_width.set(state.full_width);
                    *p.preview.borrow_mut() = state.preview;
                    p.current_load.set(state.load);
                    if p.terminal.replace(state.terminal) != state.terminal {
                        p.canvas.borrow_mut().take();
                        p.grid_canvas.borrow_mut().take();
                    }
                }
            }
        }
    }

    /// Each leaf's persisted content, resolved from the snapshot's WINDOW-KEYED
    /// maps by the pane's own Neovim window handle — or `None` if any leaf is
    /// unresolvable.
    ///
    /// `Snapshot::previews` and `Snapshot::win_buffers` are filled from
    /// `nvim_list_wins()` by `runtime/nvim/init.lua`, so this answers with no RPC and
    /// no refresh.
    ///
    /// **There is no grid filter here, deliberately.** The grid is irrelevant to a
    /// window-keyed read, and a leaf whose grid has not resolved is now covered by
    /// the map lookup — it answers [`pane_layout::WinContent::Unknown`] and refuses
    /// the tab, rather than being silently dropped into an empty leaf.
    ///
    /// The `""` a leaf may carry comes only from `win_buffers[win].path` being
    /// genuinely `None` — a real unnamed buffer. Absence is never mapped onto it;
    /// see [`pane_layout::resolve_leaves`].
    fn leaf_contents(&self) -> Option<HashMap<PaneId, pane_layout::LeafContent>> {
        // A terminal pane's session, beside its content, so its cwd is read once the guard drops.
        let leaves: Vec<(PaneId, pane_layout::WinContent, Option<TerminalId>)> = {
            let core_ref = self.core.borrow();
            let core = core_ref.as_ref()?;
            // ONE guard, bound to a local, dropped with the panes borrow at the end of this
            // block and before any other call.
            let snap = core.read_snapshot();
            let leaves = self.published.borrow().leaves();
            let panes = self.panes.borrow();
            leaves
                .into_iter()
                .map(|id| {
                    let terminal = panes
                        .get(&id)
                        .and_then(|p| snap.win_buffers.get(&p.win))
                        .and_then(|buf| buf.terminal);
                    let content = panes
                        .get(&id)
                        .map_or(pane_layout::WinContent::Unknown, |p| {
                            match snap.previews.get(&p.win) {
                                Some(info) => pane_layout::WinContent::Preview(
                                    info.source_path.to_string_lossy().into_owned(),
                                ),
                                None => match snap.win_buffers.get(&p.win) {
                                    Some(buf) => pane_layout::WinContent::Buffer(
                                        buf.path
                                            .as_ref()
                                            // `None` is a real unnamed buffer, resolved as `""`, never the absent-window case above.
                                            .map(|path| path.to_string_lossy().into_owned())
                                            .unwrap_or_default(),
                                    ),
                                    None => pane_layout::WinContent::Unknown,
                                },
                            }
                        });
                    (id, content, terminal)
                })
                .collect()
        };
        let leaves: Vec<(PaneId, pane_layout::WinContent)> = {
            let core_ref = self.core.borrow();
            let core = core_ref.as_ref()?;
            leaves
                .into_iter()
                .map(|(id, content, terminal)| match terminal {
                    Some(session) => (
                        id,
                        pane_layout::WinContent::Terminal(
                            core.terminal_cwd(session)
                                .map(|cwd| cwd.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        ),
                    ),
                    None => (id, content),
                })
                .collect()
        };
        pane_layout::resolve_leaves(&leaves)
    }

    /// The tab's gather answer for the saved window state.
    ///
    /// [`pane_layout::LayoutGather::Refuse`] when [`Self::leaf_contents`] could not
    /// resolve every leaf, which means "contribute the CACHE" one layer up rather
    /// than "contribute nothing"; otherwise [`pane_layout::LayoutGather::Ready`]
    /// carrying the encoded root, whatever its shape.
    ///
    /// No core call beyond the one snapshot read [`Self::leaf_contents`] takes, so
    /// this is affordable for every tab on every render wake.
    ///
    /// **The terminal drawer is excluded BY CONSTRUCTION and needs no branch here.**
    /// This walks the published tree's leaves, and the drawer is not one, so it never persists:
    /// `specs/terminal-panes.md` § Session restore keeps the drawer out of the saved tree,
    /// and a terminal leaf restores as a split pane, never as the drawer. Putting the
    /// drawer in the tree is what would break this, not editing this function.
    ///
    /// The root carries each leaf's last captured view ([`Self::views`]). `zoomed` and
    /// `focused` are [`pane_layout::pane_ref`]'s references to the zoomed and the active
    /// pane, so a zoomed or focused drawer is saved as the drawer. The drawer entry is
    /// whether a drawer is bound, with this tab's share. With no published tree, before the
    /// first pane binds, it refuses.
    fn layout_snapshot(&self) -> pane_layout::LayoutGather {
        let published = self.published.borrow().clone();
        let Some(layout) = published.root.as_ref() else {
            return pane_layout::LayoutGather::Refuse;
        };
        let Some(contents) = self.leaf_contents() else {
            return pane_layout::LayoutGather::Refuse;
        };
        let root = pane_layout::encode_with_views(layout, &contents, &self.views.borrow());
        pane_layout::LayoutGather::Ready(LiveLayout {
            root,
            zoomed: pane_layout::pane_ref(layout, published.drawer, published.zoomed),
            focused: pane_layout::pane_ref(layout, published.drawer, published.active),
            drawer: wolf_core::app_state::Drawer {
                open: published.drawer.is_some(),
                share: published.drawer_share,
            },
        })
    }

    /// Captures tree leaf `pane`'s view into [`Self::views`], at one of
    /// `specs/application-state.md` §4's moments.
    ///
    /// Skips a pane that is not bound, the drawer, which is no tree leaf, and a terminal pane. A preview takes
    /// its last reported scroll, unless its saved scroll still waits to apply or nothing
    /// was reported. An edit pane takes `WolfCore::window_cursor`, a BLOCKING RPC issued
    /// only while [`state_seam::may_capture_cursor`] holds; a `None` keeps the last view.
    /// An edit pane whose restored view still waits to apply ([`Self::apply_pending_views`])
    /// keeps its seed, since until then Neovim shows a re-scrolled top line.
    fn capture_view(&self, pane: PaneId) {
        if !self.published.borrow().leaves().contains(&pane) {
            return;
        }
        let bound = self.panes.borrow().get(&pane).map(|p| {
            (
                p.win,
                p.preview.borrow().is_some(),
                p.terminal.get().is_some(),
                p.reported_scroll.get(),
                p.pending_scroll.get().is_some(),
                p.pending_view.get().is_some(),
            )
        });
        let Some((win, preview, terminal, reported, waiting, view_waiting)) = bound else {
            return;
        };
        if terminal {
            return;
        }
        if preview {
            if let (Some(scroll), false) = (reported, waiting) {
                self.views
                    .borrow_mut()
                    .insert(pane, PaneView::Preview { scroll });
            }
            return;
        }
        if view_waiting {
            return;
        }
        let read = {
            let core_ref = self.core.borrow();
            core_ref.as_ref().and_then(|core| {
                state_seam::may_capture_cursor(Some(core.liveness()))
                    .then(|| core.window_cursor(win))
                    .flatten()
            })
        };
        if let Some(read) = read {
            self.views.borrow_mut().insert(
                pane,
                PaneView::Edit {
                    cursor: read.cursor,
                    top_line: read.top_line,
                },
            );
        }
    }

    /// Captures every bound tree leaf's view ([`Self::capture_view`]).
    fn capture_viewports(&self) {
        let leaves = self.published.borrow().leaves();
        for pane in leaves {
            self.capture_view(pane);
        }
    }

    /// `(panes with a RESOLVED grid, windows nvim has reported a buffer or a preview
    /// source for)` — the two readiness counts [`crate::state_seam::may_snapshot`] gates on.
    ///
    /// The reported count is `win_buffers.len() + previews.len()`, not
    /// `win_buffers.len()` alone: preview windows are omitted from `win_buffers`
    /// entirely, so a tab in which EVERY window is a preview reports zero, and
    /// `may_snapshot` refuses. Persistence then silently stops updating for that tab
    /// — reachable by previewing into the active pane of a one-pane window. The two
    /// maps are disjoint by construction, so summing them cannot double-count.
    fn snapshot_readiness(&self) -> (usize, usize) {
        let bound = self
            .panes
            .borrow()
            .values()
            .filter(|p| p.grid.get().is_some())
            .count();
        let reported = {
            let core_ref = self.core.borrow();
            core_ref.as_ref().map_or(0, |core| {
                let snap = core.read_snapshot();
                snap.win_buffers.len() + snap.previews.len()
            })
        };
        (bound, reported)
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
        let views: Vec<(i64, WindowCursor)> = {
            let panes = self.panes.borrow();
            shown
                .iter()
                .filter_map(|(id, _, _)| {
                    let p = panes.get(id)?;
                    Some((p.win, p.pending_view.take()?))
                })
                .collect()
        };
        if let Some(core) = self.core.borrow().as_ref() {
            for (win, view) in views {
                core.set_window_cursor(win, view);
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
        editor_inset::column_cap(full_width, self.metrics.cell_w)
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
        editor_inset::grid_size_for_pane(
            width,
            height,
            self.statusbar.height,
            EDITOR_PADDING_PX,
            self.metrics.cell_h,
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
        editor_inset::grid_rect(width, height, self.statusbar.height, EDITOR_PADDING_PX, cap)
    }

    /// The pane-local rectangle `area`'s grid paints into, from its CURRENT
    /// allocation and under `cap`.
    fn pane_grid_rect(&self, area: &gtk::DrawingArea, cap: ColumnCap) -> GridRect {
        self.pane_grid_rect_for(f64::from(area.width()), f64::from(area.height()), cap)
    }

    /// The `(grid, cols, rows)` pane `pane_id` owes Neovim, or `None` when the size
    /// it last asked for is still current.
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
        let size = self.pane_grid_size(width, height, self.pane_cap(p.full_width.get()));
        if p.requested_grid.get() == Some(size) {
            return None;
        }
        p.requested_grid.set(Some(size));
        Some((grid, size.0, size.1))
    }

    /// Re-requests every bound pane's grid size.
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
        // Floor of one grid cell plus strip and gutters: with `shrink-*-child(false)` no child starves,
        // and a bare-cell floor could round a grid to nothing, reflowing its buffer to one column.
        let (min_w, min_h) = editor_inset::min_pane_size(
            self.metrics.cell_w,
            self.metrics.cell_h,
            self.statusbar.height,
            EDITOR_PADDING_PX,
        );
        area.set_content_width(cell_floor(min_w));
        area.set_content_height(cell_floor(min_h));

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

        // Position recording only: `scroll` carries no coordinates. Not for drag, since it stops at the
        // widget edge, which the gesture above avoids.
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
            motion.connect_enter(move |c, x, y| {
                if let Some(inner) = weak.upgrade() {
                    inner.record_pointer(pane_id, x, y, c.current_event_state());
                }
            });
            area.add_controller(motion);
        }

        area
    }

    /// Handles a pane area resize: resize the pane's own grid, re-frame a preview's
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
        let height = area_height + self.cmdline_area.height();
        if width <= 0 || area_height <= 0 {
            return;
        }
        let global = grid_size_for(width, height, self.metrics.cell_w, self.metrics.cell_h);
        let area = grid_size_for(width, area_height, self.metrics.cell_w, self.metrics.cell_h);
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
    /// Reached from an area's primary press ([`Self::on_pane_press`]) and from a press in
    /// a preview's page, through the web view's click gesture that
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
        // preview's web view on a host no longer in the tree.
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
        // Before the panes go: core rescans the file tree on a terminal's focus loss.
        self.sync_terminal_focus(false);
        self.terminal_sizers.borrow_mut().clear();
        self.sent_terminal_sizes.borrow_mut().clear();
        // Forgotten, so the fresh Neovim's first layout reads as new and no view is captured
        // from the dead Neovim's windows.
        self.published.replace(Arc::new(PaneLayout::default()));
        self.panes.borrow_mut().clear();
        self.views.borrow_mut().clear();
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

    /// Reacts to a render wake (see [`PaneInner::on_render_wake`]).
    pub fn on_render_wake(&self) {
        // `pane.wake`: once per refreshed tab, also reached from launch and restart, so its count may
        // exceed `wake.tabs`'s. See `frame_stats`'s count identities.
        let _guard = frame_metrics::scope(Bucket::PaneWake);
        self.inner.on_render_wake();
    }

    /// Reacts to a wake that runs only the terminal panes
    /// ([`crate::wake_pass::WakePass::Terminals`]): sizes the sessions and redraws each
    /// terminal pane whose frame moved, and nothing else.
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

    /// Hands a saved tab, as `wolf_core::app_state::restored_tab` rewrote it, to core's pane
    /// model (`WolfCore::restore_panes`), which rebuilds it on the first sync with one pane
    /// bound, and keeps its root for [`PaneInner::seed_restored_views`].
    ///
    /// Called from `tab_view::TabsHandle::open_tab` before `present()`, with the
    /// tab carried on that tab's `state_seam::TabPlan`.
    pub fn request_layout_rebuild(&self, restored: TabContent) {
        *self.inner.restored_views.borrow_mut() = restored.root.clone();
        if let Some(core) = self.inner.core.borrow().as_ref() {
            core.restore_panes(&restored);
        }
    }

    /// The tab's gather answer for the saved window state (see
    /// [`PaneInner::layout_snapshot`]): `Refuse` means "contribute the cache".
    #[must_use]
    pub fn layout_snapshot(&self) -> pane_layout::LayoutGather {
        self.inner.layout_snapshot()
    }

    /// Captures every tree leaf's cursor and top line, or preview scroll, for the next
    /// save: `specs/application-state.md` §4's tab-switch, window-close and quit moments.
    /// An edit pane's read is a BLOCKING `WolfCore::window_cursor`, issued only against
    /// an `Alive` Neovim ([`crate::state_seam::may_capture_cursor`]).
    pub fn capture_viewports(&self) {
        self.inner.capture_viewports();
    }

    /// `(panes with a resolved grid, windows nvim has reported buffers for)`, for
    /// `state_seam::may_snapshot` (see [`PaneInner::snapshot_readiness`]).
    #[must_use]
    pub fn snapshot_readiness(&self) -> (usize, usize) {
        self.inner.snapshot_readiness()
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
    ///   QUIT/RELAUNCH case, which the layout persistence in this module's "Layout
    ///   persistence" section DOES restore: that path reads a saved tree out of the store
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

    /// Toggle Terminal on this tab: core's `PaneOp::ToggleDrawer`, which opens, focuses or hides
    /// the drawer.
    pub fn toggle_terminal(&self) {
        self.inner.pane_op(PaneOp::ToggleDrawer);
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

/// Builds the pane view (container, pane area host, cmdline strip) and returns a
/// [`PaneHandle`]. No panes exist until a wake reads a layout core published with one.
#[must_use]
pub fn build(core: &Rc<RefCell<Option<WolfCore>>>, metrics: &Rc<CellMetrics>) -> PaneHandle {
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

    let pane_area = gtk::Box::new(gtk::Orientation::Vertical, 0);
    pane_area.set_hexpand(true);
    pane_area.set_vexpand(true);

    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    container.append(&pane_area);
    container.append(&cmdline_area);

    // Measured once: `metrics` never changes. Device pixels, the unit of `statusbar_layout` here and
    // of Cairo. The UI family is read once per tab, so a `gtk-font-name` change reaches new tabs.
    let primary_px = metrics.size_px;
    let secondary_px = statusbar_layout::secondary_font_size(primary_px);
    let statusbar = statusbar_layout::statusbar_layout(
        primary_px,
        secondary_px,
        STATUSBAR_VERTICAL_PADDING,
        STATUSBAR_LINE_GAP,
    );
    // `gtk::Settings::default()` answers None with no display; `ui_font_family` then
    // answers None as well and the strip keeps the base description's family.
    let ui_family = ui_font_family(
        gtk::Settings::default()
            .and_then(|s| s.gtk_font_name())
            .as_deref(),
    );

    let inner = Rc::new(PaneInner {
        panes: RefCell::new(HashMap::new()),
        container,
        pane_area,
        cmdline_area: cmdline_area.clone(),
        toast_area: toast_area.clone(),
        pum_area: pum_area.clone(),
        toast_scroll: Cell::new(0),
        toast_scroll_acc: Cell::new(ScrollAccumulator::new()),
        toast_lines: Cell::new(0),
        toast_was_prompt: Cell::new(false),
        statusbar,
        statusbar_primary: strip_font(&metrics.font, ui_family.as_deref(), primary_px, false),
        statusbar_primary_bold: strip_font(&metrics.font, ui_family.as_deref(), primary_px, true),
        statusbar_secondary: strip_font(&metrics.font, ui_family.as_deref(), secondary_px, false),
        metrics: metrics.clone(),
        core: core.clone(),
        published: RefCell::new(Arc::new(PaneLayout::default())),
        drawer_divider: RefCell::new(None),
        views: RefCell::new(HashMap::new()),
        restored_views: RefCell::new(None),
        preview_coalescer: RefCell::new(PreviewCoalescer::new()),
        terminal_sizers: RefCell::new(BTreeMap::new()),
        sent_terminal_sizes: RefCell::new(BTreeMap::new()),
        reported_focus: Cell::new(None),
        tab_focused: Cell::new(false),
        tab_selected: Cell::new(true),
        pending_terminal: RefCell::new(None),
        sent_global: Cell::new(None),
        sent_area: Cell::new(None),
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

    PaneHandle { inner }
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
/// clicked inside a preview ([`crate::preview_link::PreviewLink::OpenExternally`]).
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

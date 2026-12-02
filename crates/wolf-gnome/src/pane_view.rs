//! The native GTK pane-tree view for `wolf-gnome` (the split-panes UI).
//!
//! This is the GTK glue that turns the pure [`crate::layout`]
//! [`PaneTree`] into a live tree of nested `gtk::Paned`s, one `gtk::DrawingArea`
//! per pane, plus a one-row **cmdline strip** along the bottom. It mirrors the
//! `tree_view.rs` / `picker.rs` patterns: `Rc`/`RefCell`/`Cell` interior mutability
//! on the single GTK main thread, a `Weak` upgrade inside every widget closure to
//! avoid reference cycles, and short snapshot/borrow scopes (never held across a
//! `WolfCore` call).
//!
//! The `pane_view_*.rs` files beside this one are its child modules, one concern each, declared
//! through `#[path]` so that they read `PaneInner`'s private fields.
//!
//! ## Per-pane render
//!
//! Each pane binds to a Neovim window (`win`) and its grid (`>= 2`, resolved via
//! `win_pos`; pending until then). A pane's draw func paints ITS grid via the pure
//! [`crate::paint`] seam, and the cursor is drawn only in the pane that owns the
//! cursor's grid (`cursor.grid`). Panes NEVER paint grid 1.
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
//! ## Intents
//!
//! On each render wake [`PaneHandle::on_render_wake`] creates the first pane when a
//! window grid appears, drains layout intents ([`wolf_core::WolfCore::drain_intents`])
//! to apply splits (mutate the tree + bind a new pane) and focus-direction moves
//! (resolve the neighbour in the tree + `focus_win`), detects closed windows (a
//! bound pane whose grid vanished) and collapses them, resolves pending pane grids,
//! and reconciles the active pane from `active_win`.
//!
//! ## Layout persistence
//!
//! This module is both halves of the pane-layout persistence path:
//!
//! - **Save.** [`PaneHandle::layout_snapshot`] walks the live tree and resolves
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
//! - **Restore.** One route: [`PaneHandle::request_layout_rebuild`] queues the saved
//!   tree at launch for the tab's first wake at which a window grid exists
//!   ([`PaneInner::consume_pending_layout`]). It ends in
//!   [`PaneInner::apply_layout_rebuild`] and `WolfCore::rebuild_layout`, a blocking
//!   RPC against the tab's own Neovim and documented there; each restored tab costs
//!   at most one. [`PaneInner::restore_extras`] then applies the saved focus, zoom,
//!   drawer and views, and [`PaneInner::apply_pending_views`] applies each edit pane's
//!   view again once the tab's shown grids have settled.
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
//! Pane `DrawingArea`s are ephemeral — `detect_closes` destroys one whenever its
//! Neovim window closes — so they are never made focusable and nothing ever calls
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
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use wolf_core::app_state::{Node, TabContent};
use wolf_core::{
    CursorShape, InputEvent, LayoutIntent, OpenWait, PaneStatus, PreviewInfo, Rgb, Snapshot,
    SplitOrientation, TerminalCommand, TerminalId, TerminalTarget, WindowCursor, WolfCore,
};

use crate::drawer::{self, DrawerShare, DrawerState};
use crate::editor_inset::{self, ColumnCap, GridRect, EDITOR_PADDING_PX};
use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::layout::{Orientation, PaneId, PaneTree};
use crate::liveness_ui::TerminalRestore;
use crate::mouse::{PaneScroll, ScrollAccumulator};
use crate::open_request::{self, Placement};
use crate::other_pane_seam::{self, Side, Target};
use crate::pane_layout::{self, LiveLayout, PaneView};
use crate::pane_zoom::{self, RestoreTarget, RestoreTargets, ZoomEvent};
use crate::preview_coalescer::PreviewCoalescer;
use crate::preview_ui::{self, AppLoads, PreviewLoad};
use crate::ready_seam;
use crate::refusal;
use crate::render::{draw_glyph, draw_text_line, FALLBACK_BG, FALLBACK_FG};
use crate::scrollbar;
use crate::state_seam;
use crate::statusbar_layout::{
    self, StatusbarLayout, STATUSBAR_LINE_GAP, STATUSBAR_VERTICAL_PADDING,
};
use crate::tab_view::CoreCell;
use crate::terminal::canvas::TerminalCanvas;
use crate::terminal::geometry::{self as terminal_geometry, TerminalSize};
use crate::terminal::input as terminal_input;
use crate::terminal::SMOKE_TERMINAL_ENV;
use crate::{cursor, grid_size_for, paint, CellMetrics};

#[path = "pane_view_cmdline.rs"]
mod cmdline;
#[path = "pane_view_divider.rs"]
mod divider;
#[path = "pane_view_initial.rs"]
mod initial;
#[path = "pane_view_pointer.rs"]
mod pointer;
#[path = "pane_view_preview.rs"]
mod preview;
#[path = "pane_view_statusbar_font.rs"]
mod statusbar_font;

use cmdline::strip_height;
use divider::{
    build_drawer_paned, build_layout_widget, reapply_drawer_divider, BuildCtx, DividerGuard,
};
use statusbar_font::{strip_font, ui_font_family};

/// The id of the first (root) pane. The [`PaneTree`] is constructed with this as
/// its root leaf, so the first bound pane reuses it (no `split` needed).
const FIRST_PANE_ID: PaneId = 1;

/// The `target_win` that is core's request to split rather than to reuse a named window.
const SPLIT_TARGET_WIN: i64 = 0;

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
/// across a [`WolfCore`] call (the rule this whole module follows). Four fields
/// cannot be: `status` ([`PaneStatus`] owns three `String`s), `preview`
/// ([`PreviewInfo`] owns a `PathBuf`), `web` (a `webkit6::WebView` is a
/// refcounted `GObject`) and `pending_fragment` (a `String`), so they are `RefCell`s
/// obeying the same rule by
/// discipline instead. Each is borrowed only inside a single statement — cloned or
/// copied out where it is read, written where [`PaneInner::refresh_pane_state`] or
/// [`PaneInner::sync_preview_view`] fills it — and no such borrow is ever live
/// across a core call.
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
    /// Cached rather than read at paint time because [`PaneInner::draw_pane`] holds
    /// a snapshot read guard for its whole body while `pane_status` takes
    /// `read_snapshot()` again internally, and `shell.rs`'s borrow-discipline
    /// section records that a re-entrant read can deadlock behind a queued writer.
    status: RefCell<PaneStatus>,
    /// This pane's window's `b:wolf_full_width`, read once per wake alongside
    /// `status`.
    ///
    /// Cached rather than read at use time so the paint, the pointer translation
    /// and the resize request cannot disagree INSIDE ONE FRAME — a click landing in
    /// a cell the painter did not draw is exactly what a mid-frame change of the cap
    /// produces. It is also read from the same place for the same reason `status`
    /// is: `WolfCore::full_width_for_win` takes `read_snapshot()` internally, which
    /// [`PaneInner::draw_pane`] already holds.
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
    /// The session captured at a terminal PRESS, pinned with `drag_button` for the rest of
    /// the sequence, as `drag_grid` is for an editor pane.
    drag_terminal: Cell<Option<TerminalId>>,
}

impl PaneWidgets {
    /// Binds `area` to window `win` (and `grid`, when already resolved), wraps it in
    /// the pane's host overlay, and zeroes the pointer state.
    ///
    /// Both construction sites (`ensure_initial_pane`, `apply_split`) go through
    /// here, so a future field is one edit rather than two.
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
    /// The pure pane-layout tree (split/remove/neighbour geometry).
    ///
    /// Shared by `Rc` because the divider closures `install_paned_position`
    /// installs need it and nothing else. See [`divider`]'s "Layout persistence"
    /// section for why that is an `Rc` rather than the crate's usual `Weak`.
    tree: Rc<RefCell<PaneTree>>,
    /// The per-pane widgets, keyed by [`PaneId`].
    panes: RefCell<HashMap<PaneId, PaneWidgets>>,
    /// The next pane id to allocate (starts at [`FIRST_PANE_ID`]).
    next_pane_id: Cell<PaneId>,
    /// The root container: a vertical box of `[pane_area expands][cmdline strip]`.
    container: gtk::Box,
    /// Hosts the nested `gtk::Paned`/`DrawingArea` tree (rebuilt from `tree`).
    pane_area: gtk::Box,
    /// The one-row cmdline strip, painted from [`Snapshot::cmdline`].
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
    /// The currently active pane — the cursor's target and the pane whose statusbar
    /// strip draws at full strength — if any.
    active_pane: Cell<Option<PaneId>>,
    /// The terminal drawer's binding: the pane bound to the drawer window, plus the
    /// most recently active EDITOR pane the focus bridge returns to.
    ///
    /// A `Cell` rather than a `RefCell` because [`DrawerState`] is [`Copy`], the same
    /// reason `active_pane` is one — every read is a copy out and every write a copy
    /// back, so no borrow can be held across a [`WolfCore`] call.
    ///
    /// The drawer is deliberately NOT a [`PaneTree`] leaf; `crate::drawer` and
    /// `notes/wolf-gnome/window-structure.md` hold the reasons. It IS an ordinary `panes`
    /// entry, which is what gives it a statusbar, a column cap, a grid resize and a
    /// paint with no drawer branch anywhere on those paths.
    drawer: Cell<DrawerState>,
    /// This tab's drawer share, seeded by [`build`] and moved by a drag of this tab's
    /// drawer divider alone.
    ///
    /// Outside [`DrawerState`], so [`Self::clear_drawer`] leaves it. Shared by `Rc` for the reason
    /// [`Self::tree`] is: the drawer divider's closures need it, and there is no cycle.
    drawer_share: Rc<Cell<DrawerShare>>,
    /// The drawer's divider and its guard, while both an editor widget and a drawer are bound;
    /// set by [`Self::rebuild_pane_area`] and read by [`Self::apply_drawer_frame`].
    drawer_divider: RefCell<Option<(gtk::Paned, Rc<DividerGuard>)>>,
    /// The pane this tab shows alone over the pane area, or `None` for the whole layout.
    ///
    /// Per tab. A zoom touches neither [`Self::tree`], its weights, [`Self::drawer_share`]
    /// nor [`Self::drawer`], so the layout a snapshot saves is the unzoomed one and an unzoom
    /// rebuilds it exactly. The saved window state records it as the tab's `zoomed` pane
    /// reference, which a launch re-zooms. The rules are [`crate::pane_zoom`]'s.
    zoomed: Cell<Option<PaneId>>,
    /// A saved tab awaiting realization, set ONCE at launch by
    /// [`PaneHandle::request_layout_rebuild`] and consumed by the first wake at
    /// which a window grid exists (see [`PaneInner::consume_pending_layout`]).
    pending_layout: RefCell<Option<TabContent>>,
    /// The last captured view of each tree leaf, which the gather writes into the saved
    /// tree ([`pane_layout::encode_with_views`]).
    ///
    /// Written only at `specs/application-state.md` §4's capture moments
    /// ([`Self::capture_view`]) and seeded at restore, never on every wake, so a save
    /// writes the view of the last capture. A restart clears it and captures nothing.
    views: RefCell<HashMap<PaneId, PaneView>>,
    /// A restored drawer's zoom and focus, waiting for the drawer the restore reopened to
    /// bind ([`Self::apply_drawer_open`]). Readiness waits for it.
    pending_drawer_restore: Cell<Option<RestoreTargets>>,
    /// A restored pane zoom deferred past the drawer's bind, which unzooms, and applied
    /// by [`Self::update_active_pane`] on the wake that focuses that pane.
    pending_restore_zoom: Cell<Option<PaneId>>,
    /// The trailing-render state machine behind the Markdown preview
    /// ([`PaneInner::request_preview_render`]).
    ///
    /// One per TAB, never per pane. `panes` is replaced wholesale by
    /// [`PaneInner::apply_layout_rebuild`] and cleared by
    /// [`PaneInner::reset_after_restart`], so a coalescer living on a `PaneWidgets`
    /// would lose a burst's pending edge exactly when a rebuild landed mid-burst —
    /// and the rule is about the user's typing, which is not per pane. `RefCell`
    /// mirrors `tree_view::TreeInner::coalescer`.
    preview_coalescer: RefCell<PreviewCoalescer>,
    /// Per terminal session, the pane that sized it last, for [`terminal_geometry::sizer`].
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
    /// The test-only [`SMOKE_TERMINAL_ENV`] program, waiting for the first wake with a pane
    /// ([`Self::open_pending_terminal`]).
    pending_terminal: RefCell<Option<TerminalCommand>>,
    /// The terminal restore a crash-restart requested
    /// ([`PaneHandle::request_terminal_restore`]), run once by the first wake with a pane
    /// ([`Self::run_pending_terminal_restore`]).
    pending_terminal_restore: RefCell<Option<Vec<TerminalRestore>>>,
    /// Files opened from outside Wolf ([`PaneHandle::open_file`]) and files picked while the
    /// drawer is the active pane ([`PaneHandle::open_picked`]), in arrival order, placed by
    /// [`Self::run_pending_file_opens`]. A restart reset keeps them, so they land after it.
    /// Each keeps its `wolf --wait`, if any, for the core once the file is placed, and the
    /// `(line, col)` it opens at, if any.
    pending_file_opens: RefCell<VecDeque<PendingOpen>>,
    /// The pane a placed file made active, with Neovim's current window when it was asked to
    /// move. [`Self::update_active_pane`] keeps that pane until Neovim's window moves.
    pending_focus: Cell<Option<(PaneId, Option<i64>)>>,
}

/// A queued file open: its path, its `wolf --wait` and the `(line, col)` it opens at.
type PendingOpen = (PathBuf, Option<OpenWait>, Option<(u64, u64)>);

/// The event that edits `path` in Neovim's current window, at `at` when given.
fn open_event(path: &Path, at: Option<(u64, u64)>) -> InputEvent {
    let path = path.to_path_buf();
    match at {
        Some((line, col)) => InputEvent::OpenAt { path, line, col },
        None => InputEvent::Open { path },
    }
}

/// A pane [`PaneInner::readiness`] counts: its id, its grid and the size it last requested.
type ShownGrid = (PaneId, u64, Option<(u16, u16)>);

impl PaneInner {
    /// Orchestrates a render wake: ensure a first pane exists, apply layout intents,
    /// collapse closed panes, resolve pending grids, refresh each pane's statusbar
    /// text and the active pane, then queue redraws.
    fn on_render_wake(self: &Rc<Self>) {
        if self.core.borrow().is_none() {
            return;
        }
        self.ensure_initial_pane();
        // A restored layout replaces every pane, so nothing else this wake looks at the new tree:
        // return early and let the next wake drive the normal path.
        if self.consume_pending_layout() {
            return;
        }
        // Before `refresh_pane_state`, so this very wake binds the session to its pane.
        self.open_pending_terminal();
        self.run_pending_terminal_restore();
        // After every restore step, any of which would replace the pane a file lands in.
        self.run_pending_file_opens();
        self.apply_intents();
        self.detect_closes();
        self.resolve_pending_grids();
        // After `resolve_pending_grids`, the last step that can bind a grid, and before `queue_redraw`,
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
        // After `refresh_pane_state`, which caches the flag the cap depends on; before
        // `update_active_pane`, so the order stays: read core state, then decide, then paint.
        self.sync_pane_grids();
        // After `sync_pane_grids`, so a grid it has just asked to resize does not count as settled.
        self.apply_pending_views();
        self.update_active_pane();
        // After `update_active_pane`: the active pane is the one that sizes a session it shows.
        self.sync_terminal_sizes();
        // After `sync_pane_grids`, whose re-requested rect a grid-anchored popup reads; before
        // `queue_redraw`, since it decides whether either surface is on screen.
        self.refresh_message_surfaces();
        self.queue_redraw();
    }

    /// Opens the [`SMOKE_TERMINAL_ENV`] session in the active pane's window, once, on the
    /// first wake that has a pane. Test-only: nothing else sets `pending_terminal`.
    ///
    /// `WolfCore::open_terminal` is a blocking RPC, reachable only through this hook. It
    /// returns with the binding already in `Snapshot::win_buffers`, so the session is this
    /// pane's before the wake paints, and before any readiness file can be written.
    fn open_pending_terminal(&self) {
        if self.pending_terminal.borrow().is_none() {
            return;
        }
        let win = self
            .active_pane
            .get()
            .and_then(|id| self.panes.borrow().get(&id).map(|p| p.win));
        let Some(win) = win else {
            return;
        };
        let Some(command) = self.pending_terminal.borrow_mut().take() else {
            return;
        };
        let program = command.program.display().to_string();
        let opened = self
            .core
            .borrow()
            .as_ref()
            .and_then(|core| core.open_terminal(TerminalTarget::Window(win), Some(command)));
        if opened.is_none() {
            eprintln!(
                "wolf-gnome: {SMOKE_TERMINAL_ENV} could not open a session running {program}"
            );
        }
    }

    /// Puts a crash-restart's terminals back, once, on the first wake with a pane: each
    /// split session into a new vertical split, then the drawer. Both are input-pump
    /// events, so they land behind the files the restart reopened.
    /// See notes/crates/wolf-gnome/src/pane_view.rs.md#terminal-restore
    fn run_pending_terminal_restore(&self) {
        if self.panes.borrow().is_empty() {
            return;
        }
        let Some(steps) = self.pending_terminal_restore.borrow_mut().take() else {
            return;
        };
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        for step in steps {
            match step {
                TerminalRestore::Split(id) => {
                    let target = TerminalTarget::Split {
                        win: 0,
                        orientation: SplitOrientation::Vertical,
                    };
                    let _ = core.queue_bind_terminal(id, target);
                }
                TerminalRestore::Drawer => {
                    core.toggle_terminal();
                }
            }
        }
    }

    /// Places the files [`PaneHandle::open_file`] queued, in order, once this tab is ready: a
    /// pane is bound, no saved layout, drawer restore, terminal restore or smoke terminal is
    /// pending, and [`open_request::may_place`] admits the core's liveness. A gather that
    /// refuses keeps the rest queued for a later wake.
    fn run_pending_file_opens(self: &Rc<Self>) {
        if self.pending_file_opens.borrow().is_empty()
            || self.panes.borrow().is_empty()
            || self.pending_layout.borrow().is_some()
            || self.pending_drawer_restore.get().is_some()
            || self.pending_terminal_restore.borrow().is_some()
            || self.pending_terminal.borrow().is_some()
        {
            return;
        }
        let liveness = self.core.borrow().as_ref().map(WolfCore::liveness);
        if !open_request::may_place(liveness) {
            return;
        }
        loop {
            // Checked before the pop: an `OpenWait` cannot be cloned back if the gather refuses.
            if self.pending_file_opens.borrow().is_empty() {
                return;
            }
            let pane_layout::LayoutGather::Ready(live) = self.layout_snapshot() else {
                return;
            };
            let Some((path, wait, at)) = self.pending_file_opens.borrow_mut().pop_front() else {
                return;
            };
            self.place_file(&path, live, at);
            // Even after a placement that returned early: Neovim answers 1 when no buffer shows it.
            if let Some(wait) = wait {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.wait_on(&path, wait);
                }
            }
        }
    }

    /// Places `path` by core's `specs/cli-and-file-open.md` §5.2 choice over `live`, this
    /// tab's gathered layout: unzooms first when zoomed, then focuses the editor pane already
    /// on it, opens it in an editor or preview pane, or splits the whole tab with a new pane on
    /// the left. The pane it lands in is made active at once ([`Self::focus_placed`]). With
    /// `at`, the file opens at that `(line, col)`, even in the pane already on it.
    fn place_file(self: &Rc<Self>, path: &Path, live: LiveLayout, at: Option<(u64, u64)>) {
        let content = TabContent {
            root: Some(live.root),
            focused: live.focused,
            zoomed: live.zoomed,
            ..TabContent::default()
        };
        let choice = wolf_core::choose_pane(&content, path);
        if choice.unzoom {
            self.pending_restore_zoom.set(None);
            if self.apply_zoom_event(ZoomEvent::OpenFile) {
                self.rebuild_pane_area();
            }
        }
        let leaves = self.tree.borrow().leaves();
        let Some(placement) = open_request::placement(choice.placement, &leaves) else {
            eprintln!(
                "wolf-gnome: {} not opened: its pane is past the tab's {} panes",
                path.display(),
                leaves.len()
            );
            return;
        };
        match placement {
            Placement::Focus(pane) => self.focus_placed(pane, at.map(|_| path), at),
            Placement::Open(pane) | Placement::Convert(pane) => {
                self.focus_placed(pane, Some(path), at);
            }
            Placement::SplitLeft => self.split_left(path, at),
        }
    }

    /// Moves Neovim to `pane`'s window and opens `open` there when given, at `at` when given,
    /// both on the ordered input channel, and makes `pane` active at once.
    ///
    /// At once, not on the wake Neovim reports the move: until then keys would still reach the
    /// old pane, a terminal's session among them. [`Self::pending_focus`] keeps
    /// [`Self::update_active_pane`] from reading the old window back meanwhile.
    fn focus_placed(&self, pane: PaneId, open: Option<&Path>, at: Option<(u64, u64)>) {
        let Some(win) = self.panes.borrow().get(&pane).map(|p| p.win) else {
            return;
        };
        let current = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            let current = core.read_snapshot().active_win;
            core.focus_win(win);
            if let Some(path) = open {
                core.send_input(open_event(path, at));
            }
            current
        };
        if current != Some(win) {
            self.pending_focus.set(Some((pane, current)));
        }
        self.set_active_pane(Some(pane));
    }

    /// Opens `path` in a new Neovim window left of the whole tab and binds it to a new pane
    /// left of the whole tree, then moves its cursor to `at` when given.
    /// `WolfCore::open_split_left` is a BLOCKING RPC, which
    /// [`Self::run_pending_file_opens`] issues only against an `Alive` Neovim.
    fn split_left(self: &Rc<Self>, path: &Path, at: Option<(u64, u64)>) {
        let (current, win) = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            let current = core.read_snapshot().active_win;
            let win = core.open_split_left(path);
            if win != 0 && at.is_some() {
                core.send_input(open_event(path, at));
            }
            (current, win)
        };
        if win == 0 {
            eprintln!(
                "wolf-gnome: {} not opened: Neovim made no window left of the tab",
                path.display()
            );
            return;
        }
        if self.pane_for_win(win).is_some() {
            return;
        }
        let id = self.alloc_pane_id();
        self.tree.borrow_mut().split_root_left(id);
        let grid = {
            let core_ref = self.core.borrow();
            core_ref
                .as_ref()
                .and_then(|c| c.read_snapshot().grid_for_win(win))
        };
        let area = self.make_pane_area(id);
        self.panes
            .borrow_mut()
            .insert(id, PaneWidgets::new(win, grid, area));
        self.rebuild_pane_area();
        self.pending_focus.set(Some((id, current)));
        self.set_active_pane(Some(id));
    }

    /// Sizes every session this tab shows from the content area of the pane that sizes it,
    /// sending `resize_terminal` only when the size differs from the one sent last or, for a
    /// running session, from the frame's.
    ///
    /// A session shown in several panes is sized by [`terminal_geometry::sizer`]'s pick: the
    /// active pane, else the previous sizer. Each tab's wakes size the sessions that tab
    /// shows, and an unallocated pane, such as a background tab's, sends nothing.
    fn sync_terminal_sizes(&self) {
        let mut showing: BTreeMap<TerminalId, Vec<PaneId>> = BTreeMap::new();
        let mut areas: HashMap<PaneId, (i32, i32, bool)> = HashMap::new();
        for (id, p) in self.panes.borrow().iter() {
            if let Some(session) = p.terminal.get() {
                showing.entry(session).or_default().push(*id);
                areas.insert(*id, (p.area.width(), p.area.height(), p.full_width.get()));
            }
        }
        self.terminal_sizers
            .borrow_mut()
            .retain(|session, _| showing.contains_key(session));
        self.sent_terminal_sizes
            .borrow_mut()
            .retain(|session, _| showing.contains_key(session));
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        for (session, panes) in showing {
            let previous = self.terminal_sizers.borrow().get(&session).copied();
            let Some(sizer) = terminal_geometry::sizer(&panes, self.active_pane.get(), previous)
            else {
                continue;
            };
            self.terminal_sizers.borrow_mut().insert(session, sizer);
            let Some(&(width, height, full_width)) = areas.get(&sizer) else {
                continue;
            };
            if width <= 0 || height <= 0 {
                continue;
            }
            let (cols, rows) = self.pane_grid_size(width, height, self.pane_cap(full_width));
            let size =
                terminal_geometry::size(cols, rows, self.metrics.cell_w, self.metrics.cell_h);
            let sent = self.sent_terminal_sizes.borrow().get(&session).copied();
            let stale = core
                .terminal_frame(session)
                .is_some_and(|f| f.exited.is_none() && (f.cols, f.rows) != (size.cols, size.rows));
            if sent != Some(size) || stale {
                core.resize_terminal(
                    session,
                    size.cols,
                    size.rows,
                    size.cell_w_px,
                    size.cell_h_px,
                );
                self.sent_terminal_sizes.borrow_mut().insert(session, size);
            }
        }
    }

    /// The session the active pane shows, if it is a terminal pane.
    fn active_terminal(&self) -> Option<TerminalId> {
        let id = self.active_pane.get()?;
        self.panes.borrow().get(&id)?.terminal.get()
    }

    /// The window Preview or Edit in Another Pane binds into from the active pane:
    /// [`other_pane_seam::target`]'s answer as a Neovim window, [`SPLIT_TARGET_WIN`] for a
    /// split, or `None` when no tree leaf is active or the target pane has no window yet.
    fn other_pane_target(&self, prefer: Side) -> Option<i64> {
        let active = self.active_pane.get()?;
        // The bounds `apply_focus` resolves `<C-w>h/l` over; `drawer::focus_target`'s doc
        // says why the raw pane-area size is right.
        let width = f64::from(self.pane_area.width());
        let height = f64::from(self.pane_area.height());
        let target = match self.zoomed.get() {
            Some(zoomed) => pane_zoom::other_pane_target(zoomed, self.drawer.get().id())?,
            None => other_pane_seam::target(active, prefer, &self.tree.borrow(), width, height)?,
        };
        match target {
            Target::Split => Some(SPLIT_TARGET_WIN),
            Target::Existing(pane) => self
                .panes
                .borrow()
                .get(&pane)
                .map(|p| p.win)
                .filter(|w| *w != 0),
        }
    }

    /// The session pane `pane_id` shows, if it is a terminal pane.
    fn pane_terminal(&self, pane_id: PaneId) -> Option<TerminalId> {
        self.panes.borrow().get(&pane_id)?.terminal.get()
    }

    /// Reports the focused session changing to the active pane's when `focused`, else to
    /// none: the loss of the session reported last, then the gain. Keeps `focused` for
    /// [`Self::draw_pane`]'s cursor and redraws the panes when it changes.
    fn sync_terminal_focus(&self, focused: bool) {
        if self.tab_focused.replace(focused) != focused {
            self.queue_redraw();
        }
        let current = if focused {
            self.active_terminal()
        } else {
            None
        };
        let previous = self.reported_focus.replace(current);
        let reports = terminal_input::focus_reports(previous, current);
        if reports.is_empty() {
            return;
        }
        if let Some(core) = self.core.borrow().as_ref() {
            for report in reports {
                core.terminal_focus(report.session, report.gained);
            }
        }
    }

    /// Consumes a pending restored layout, if one is both set and realizable now.
    /// Returns whether the layout was applied (the caller then skips the rest of
    /// the wake).
    ///
    /// Three non-applying cases, deliberately distinguished:
    ///
    /// - nothing pending → `false`;
    /// - no pane bound yet (no window grid has appeared) → `false` and the
    ///   pending value is **kept**, so the next wake retries;
    /// - more than one pane already exists → the pending value is **taken** and
    ///   dropped with a message. Splits made before the restore could run mean the
    ///   saved topology no longer describes this tab, and rebuilding over it would
    ///   discard live windows.
    ///
    /// A root that is `None` or [`pane_layout::is_empty_leaf`] rebuilds no Neovim
    /// windows: the bound pane is its leaf 0, [`Self::restore_extras`] still applies the
    /// saved focus, zoom and drawer, and the wake goes on (`false`). Any other root goes
    /// through [`Self::apply_layout_rebuild`].
    fn consume_pending_layout(self: &Rc<Self>) -> bool {
        if self.pending_layout.borrow().is_none() {
            return false;
        }
        let pane_count = self.panes.borrow().len();
        if pane_count == 0 {
            // No window grid yet. Do NOT take the pending value.
            return false;
        }
        let Some(saved) = self.pending_layout.borrow_mut().take() else {
            return false;
        };
        if pane_count != 1 {
            eprintln!(
                "wolf-gnome: {pane_count} panes already exist at restore time; \
                 dropping the saved pane layout"
            );
            return false;
        }
        match saved.root.as_ref() {
            Some(root) if !pane_layout::is_empty_leaf(root) => {
                self.apply_layout_rebuild(&saved);
                true
            }
            root => {
                let leaf_ids = self.tree.borrow().leaves();
                let active = self.restore_extras(&saved, root, &leaf_ids);
                self.rebuild_pane_area();
                self.set_active_pane(active);
                false
            }
        }
    }

    /// Applies a restored tab's extras to its leaves, `leaf_ids` in depth-first order,
    /// and answers the pane to make active: the saved focus, else the first leaf.
    ///
    /// It seeds [`Self::views`], each preview's `pending_scroll` and each edit pane's
    /// `pending_view` from `root`, and
    /// maps the saved zoom and focus through [`pane_zoom::restore_targets`]. A saved open
    /// drawer is reopened with `WolfCore::toggle_terminal`, which starts a fresh shell in
    /// the tab's Neovim's directory, followed by a `focus_win` of a focused leaf, both on
    /// the ordered input channel. Only when that toggle was queued do the zoom and focus wait
    /// in [`Self::pending_drawer_restore`] for the drawer's bind; otherwise a pane zoom
    /// applies at once, and the caller rebuilds the pane area.
    fn restore_extras(
        &self,
        content: &TabContent,
        root: Option<&Node>,
        leaf_ids: &[PaneId],
    ) -> Option<PaneId> {
        let seeded = root.map_or_else(HashMap::new, |root| {
            pane_layout::saved_views(root, leaf_ids)
        });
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

        let drawer_open = content.drawer.is_some_and(|d| d.open);
        let targets =
            pane_zoom::restore_targets(content.zoomed, content.focused, drawer_open, leaf_ids);
        let focus = match targets.focus {
            Some(RestoreTarget::Pane(id)) => Some(id),
            Some(RestoreTarget::Drawer) | None => None,
        };
        let focus_win = focus.and_then(|id| self.panes.borrow().get(&id).map(|p| p.win));
        let reopened = drawer_open
            && self.core.borrow().as_ref().is_some_and(|core| {
                let sent = core.toggle_terminal();
                if sent {
                    if let Some(win) = focus_win {
                        core.focus_win(win);
                    }
                }
                sent
            });
        // A drawer whose shell cannot start never binds, so it restores as if saved closed.
        if reopened {
            self.pending_drawer_restore.set(Some(targets));
        } else if let Some(RestoreTarget::Pane(id)) = targets.zoom {
            self.apply_zoom_event(ZoomEvent::Restore(id));
        }
        focus.or_else(|| leaf_ids.first().copied())
    }

    /// Realizes a saved pane tree: ask nvim to rebuild the windows, then rebind
    /// every pane onto the returned handles in DFS order.
    ///
    /// The order below is load-bearing:
    ///
    /// 1. **Validate first.** [`pane_layout::decode`] rejects a malformed tree
    ///    BEFORE any spec is rendered, so nvim is never asked to realize one.
    /// 2. Render the spec via `wolf_core::app_state::tab_rebuild_spec`.
    /// 3. Call `rebuild_layout` under a SHORT borrow in its own statement.
    ///
    ///    **This is a BLOCKING RPC**, one of those this crate issues
    ///    (`notes/wolf-gnome/crash-and-stall-recovery.md`). It is acceptable HERE
    ///    because it runs at most once per restored tab, at launch or after Open
    ///    Folder, on that tab's first wake with a window grid and against that tab's
    ///    own Neovim, bounded at launch by `state_seam::MAX_RESTORE_TABS` and
    ///    `state_seam::MAX_RESTORE_NEOVIMS` — and never on the crash/restart path,
    ///    see `shell.rs`'s rule against a blocking query on the restart path. A
    ///    wedged nvim at launch marks the core `NotResponding`, and the crash
    ///    overlay presents it.
    /// 4. A handle count that does not match the decoded leaf count aborts,
    ///    leaving the single already-bound pane intact, with no extras applied.
    ///
    /// [`Self::restore_extras`] then applies the saved focus, zoom, drawer and views. The
    /// rebuild left Neovim's current window on the zoomed leaf, else the focused one, since
    /// `tab_rebuild_spec` marks it, so no later wake reads a focus move off it.
    fn apply_layout_rebuild(self: &Rc<Self>, content: &TabContent) {
        let Some(root) = content.root.as_ref() else {
            return;
        };
        let first_id = self.next_pane_id.get();
        let Some((tree, leaf_ids)) = pane_layout::decode(root, first_id) else {
            eprintln!("wolf-gnome: saved pane layout is unusable; keeping the fresh single pane");
            return;
        };
        let Some(spec) = wolf_core::app_state::tab_rebuild_spec(content) else {
            return;
        };
        let handles = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            core.rebuild_layout(&spec)
        };
        if handles.len() != leaf_ids.len() {
            eprintln!(
                "wolf-gnome: rebuild_layout returned {} window handles for {} saved leaves; \
                 keeping the fresh single pane",
                handles.len(),
                leaf_ids.len()
            );
            return;
        }

        let mut new_panes: HashMap<PaneId, PaneWidgets> = HashMap::new();
        for (win, id) in handles.iter().zip(leaf_ids.iter()) {
            let grid = {
                let core_ref = self.core.borrow();
                core_ref
                    .as_ref()
                    .and_then(|c| c.read_snapshot().grid_for_win(*win))
            };
            let area = self.make_pane_area(*id);
            new_panes.insert(*id, PaneWidgets::new(*win, grid, area));
        }

        *self.tree.borrow_mut() = tree;
        *self.panes.borrow_mut() = new_panes;
        self.next_pane_id
            .set(first_id + u64::try_from(leaf_ids.len()).unwrap_or(0));
        // Defensive, and unreachable: every caller runs at launch, before any drawer can open, and the
        // drawer is never a restored leaf. Without it `DrawerState` could name a pane nothing holds.
        self.clear_drawer();
        self.zoomed.set(None);
        // Before the rebuild, so the first build already shows a zoomed host alone.
        let active = self.restore_extras(content, Some(root), &leaf_ids);

        // The guarded path: it samples focus before teardown, and its remove loop unparents the old
        // single pane's area, `pane_area`'s only child and no longer in `panes`.
        self.rebuild_pane_area();
        self.set_active_pane(active);
        self.resolve_pending_grids();
        // Without this every restored pane paints `[No Name]` for one frame: this
        // path early-returns from the wake, so the normal refresh never runs.
        self.refresh_pane_state();
        // Same early return, same reason: a restored preview would wait a wake for its web view,
        // showing the empty scratch grid.
        self.refresh_previews();
        // Same again: a restored full-width pane would spend a frame capped, since nothing else on this
        // path re-requests a grid size.
        self.sync_pane_grids();
        self.queue_redraw();
    }

    /// Reads every bound pane's statusbar strings, its column-cap flag and — for a
    /// preview pane — its bound source and that source's `changedtick`, and caches
    /// all of them on the pane.
    ///
    /// **This is the only place `WolfCore::pane_status`, `full_width_for_win` and
    /// `display_path` are called**, and the cache is what makes that possible:
    /// [`Self::draw_pane`] holds a snapshot read guard for its whole body while all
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
            // ONE guard, bound to a local, dropped with the tree and panes borrows
            // at the end of this block and before any other call.
            let snap = core.read_snapshot();
            let tree = self.tree.borrow();
            let panes = self.panes.borrow();
            tree.leaves()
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
    /// This walks `tree.leaves()`, and the drawer is not a leaf, so it never persists:
    /// `specs/terminal-panes.md` § Session restore keeps the drawer out of the saved tree,
    /// and a terminal leaf restores as a split pane, never as the drawer. Putting the
    /// drawer in the tree is what would break this, not editing this function.
    ///
    /// The root carries each leaf's last captured view ([`Self::views`]). `zoomed` and
    /// `focused` are [`pane_layout::pane_ref`]'s references to the zoomed and the active
    /// pane, so a zoomed or focused drawer is saved as the drawer. The drawer entry is
    /// whether a drawer is bound, with this tab's share.
    fn layout_snapshot(&self) -> pane_layout::LayoutGather {
        let Some(contents) = self.leaf_contents() else {
            return pane_layout::LayoutGather::Refuse;
        };
        let layout = self.tree.borrow().layout();
        let drawer = self.drawer.get().id();
        let root = pane_layout::encode_with_views(&layout, &contents, &self.views.borrow());
        pane_layout::LayoutGather::Ready(LiveLayout {
            root,
            zoomed: pane_layout::pane_ref(&layout, drawer, self.zoomed.get()),
            focused: pane_layout::pane_ref(&layout, drawer, self.active_pane.get()),
            drawer: wolf_core::app_state::Drawer {
                open: drawer.is_some(),
                share: self.drawer_share.get().get(),
            },
        })
    }

    /// Captures tree leaf `pane`'s view into [`Self::views`], at one of
    /// `specs/application-state.md` §4's moments.
    ///
    /// Skips a pane that is not bound, the drawer, and a terminal pane. A preview takes
    /// its last reported scroll, unless its saved scroll still waits to apply or nothing
    /// was reported. An edit pane takes `WolfCore::window_cursor`, a BLOCKING RPC issued
    /// only while [`state_seam::may_capture_cursor`] holds; a `None` keeps the last view.
    /// An edit pane whose restored view still waits to apply ([`Self::apply_pending_views`])
    /// keeps its seed, since until then Neovim shows a re-scrolled top line.
    fn capture_view(&self, pane: PaneId) {
        if self.drawer.get().is_drawer(pane) || !self.tree.borrow().leaves().contains(&pane) {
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
        let leaves = self.tree.borrow().leaves();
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
    /// to what this pane view requested, and whether a saved layout, a restored
    /// drawer's bind, or a shown pane's restored view is pending.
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
        let layout_pending = self.pending_layout.borrow().is_some()
            || self.pending_drawer_restore.get().is_some()
            || view_pending;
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
        let alone = pane_zoom::shown_alone(self.zoomed.get(), &bound_ids);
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
    /// once, when this tab has settled: no saved layout or drawer restore is pending, and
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
        if !any_waiting
            || self.pending_layout.borrow().is_some()
            || self.pending_drawer_restore.get().is_some()
        {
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

    /// Drains and applies all pending layout intents (splits, focus moves and the
    /// terminal drawer).
    ///
    /// [`LayoutIntent::DrawerOpen`] binds the drawer through
    /// [`Self::apply_drawer_open`]. There is no matching CLOSE intent and there is
    /// not meant to be one — `wolf_core::layout` records that hiding the drawer is a
    /// plain window close, so [`Self::detect_closes`] is what unbinds it. The
    /// drawer's own rulebook is [`crate::drawer`] and its durable constraints are in
    /// `notes/wolf-gnome/window-structure.md`.
    ///
    /// The match stays EXHAUSTIVE rather than taking a `_` wildcard, so adding a
    /// variant to the shared `wolf_core::LayoutIntent` breaks this build rather than
    /// being silently swallowed here.
    fn apply_intents(self: &Rc<Self>) {
        let intents = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            core.drain_intents()
        };
        for intent in intents {
            match intent {
                LayoutIntent::Split {
                    orientation,
                    from,
                    win,
                } => self.apply_split(orientation, from, win),
                LayoutIntent::FocusDir { dir, from } => self.apply_focus(dir, from),
                LayoutIntent::DrawerOpen { win } => self.apply_drawer_open(win),
            }
        }
    }

    /// Binds the terminal drawer to Neovim window `win`: a new pane recorded in
    /// [`Self::drawer`] and in `panes`, but NOT in [`PaneTree`].
    ///
    /// The pane is an ordinary
    /// `panes` entry, so it picks up its statusbar, its column cap, its own
    /// `resize_grid` and its paint from the existing per-pane paths; what it does
    /// not pick up is a place in the tree, and [`Self::rebuild_pane_area`] is
    /// therefore the one thing that has to know about it structurally.
    ///
    /// **The idempotence guard reads [`DrawerState::is_open`], never
    /// `panes.contains_key`, and that is deliberate.** A guard that consulted
    /// `panes` would SELF-HEAL after an in-place Neovim restart — the restart
    /// clears `panes` but not this field — and would thereby delete the only
    /// falsifier the restart smoke has. The clearing belongs to
    /// [`Self::reset_after_restart`], where it can be observed to be missing; it
    /// must not be papered over here.
    ///
    /// The grid may be unresolved at this point and is left pending if so, the same
    /// as [`Self::apply_split`]. Nothing races it: the drawer's grid is created
    /// before the intent is emitted, so `grid_for_win` answers on this very wake.
    ///
    /// A drawer a restore reopened takes its [`Self::pending_drawer_restore`] here.
    fn apply_drawer_open(self: &Rc<Self>, win: i64) {
        let mut state = self.drawer.get();
        if state.is_open() || self.pane_for_win(win).is_some() {
            return;
        }
        self.apply_zoom_event(ZoomEvent::DrawerOpen);
        let id = self.alloc_pane_id();
        state.bind(id);
        // Published BEFORE the rebuild, because `rebuild_pane_area` reads this field
        // to find the host it has to append below the tree.
        self.drawer.set(state);

        let grid = {
            let core_ref = self.core.borrow();
            core_ref
                .as_ref()
                .and_then(|c| c.read_snapshot().grid_for_win(win))
        };
        let area = self.make_pane_area(id);
        self.panes
            .borrow_mut()
            .insert(id, PaneWidgets::new(win, grid, area));
        // A restored drawer's zoom applies now, since Neovim is on it; a pane zoom waits for its
        // pane's focus, and a pane focus moves the active pane off the drawer.
        let restore = self.pending_drawer_restore.take();
        if restore.is_some_and(|t| t.zoom == Some(RestoreTarget::Drawer)) {
            self.apply_zoom_event(ZoomEvent::Restore(id));
        }
        self.rebuild_pane_area();
        self.set_active_pane(Some(id));
        if let Some(targets) = restore {
            if let Some(RestoreTarget::Pane(leaf)) = targets.zoom {
                self.pending_restore_zoom.set(Some(leaf));
            }
            if let Some(RestoreTarget::Pane(leaf)) = targets.focus {
                self.set_active_pane(Some(leaf));
            }
        }
    }

    /// Applies a split intent: split the `from` pane (fallback: active pane), then
    /// bind a new pane to `win` (grid resolved now or pending). Idempotent if a pane
    /// already exists for `win`.
    ///
    /// A split fired from inside the DRAWER is dropped. The drawer is not a tree
    /// leaf, so
    /// [`PaneTree::split`] would no-op on it while the rest of this function still
    /// inserted a [`PaneWidgets`] — an invisible pane bound to a real Neovim window,
    /// which nothing would ever paint, size or close.
    fn apply_split(self: &Rc<Self>, orientation: SplitOrientation, from: i64, win: i64) {
        if self.pane_for_win(win).is_some() {
            return;
        }
        let Some(target) = self.pane_for_win(from).or_else(|| self.active_pane.get()) else {
            return;
        };
        if self.drawer.get().is_drawer(target) {
            return;
        }
        // After the guards, so a split the drawer drops leaves the zoom alone.
        self.apply_zoom_event(ZoomEvent::Split);
        let orient = match orientation {
            SplitOrientation::Vertical => Orientation::Vertical,
            SplitOrientation::Horizontal => Orientation::Horizontal,
        };
        let new_id = self.alloc_pane_id();
        self.tree.borrow_mut().split(target, new_id, orient);

        let grid = {
            let core_ref = self.core.borrow();
            core_ref
                .as_ref()
                .and_then(|c| c.read_snapshot().grid_for_win(win))
        };
        let area = self.make_pane_area(new_id);
        self.panes
            .borrow_mut()
            .insert(new_id, PaneWidgets::new(win, grid, area));
        self.rebuild_pane_area();
        self.set_active_pane(Some(new_id));
    }

    /// Applies a focus-direction intent: resolve the target of the `from` pane
    /// (fallback: active pane) in `dir` through [`drawer::focus_target`], then
    /// `focus_win` its window.
    ///
    /// While zoomed the move starts from the zoomed pane ([`pane_zoom::focus_origin`]) and
    /// resolves in the unzoomed tree, which a zoom never touches. A move with a target unzooms
    /// and rebuilds the pane area before the focus; one with none keeps the zoom.
    ///
    /// **The whole answer comes from the pure seam, including the editor <-> drawer
    /// bridge**, because Neovim emits `<C-w>h/j/k/l` as a PURE intent and declines to
    /// act on it: `<C-w>k` pressed inside the drawer leaves `active_win` where it
    /// was, so without the value this function computes the drawer is a room with no
    /// exit. The six rules, and why the raw pane-area size is the right thing to
    /// resolve them over, are [`drawer::focus_target`]'s.
    ///
    /// The tree borrow is a temporary bound to the `target` statement and is
    /// therefore dropped before the core borrow below — this file's rule, and not
    /// optional here: `focus_win` is a core call.
    fn apply_focus(&self, dir: wolf_core::FocusDir, from: i64) {
        let width = f64::from(self.pane_area.width());
        let height = f64::from(self.pane_area.height());
        let from = self.pane_for_win(from).or_else(|| self.active_pane.get());
        let Some(origin) = pane_zoom::focus_origin(self.zoomed.get(), from) else {
            return;
        };
        let target = drawer::focus_target(
            &self.tree.borrow(),
            origin,
            dir,
            self.drawer.get(),
            width,
            height,
        );
        if self.apply_zoom_event(ZoomEvent::FocusMove { target }) {
            self.rebuild_pane_area();
        }
        let Some(target) = target else {
            return;
        };
        let win = self.panes.borrow().get(&target).map(|p| p.win);
        if let Some(win) = win {
            if let Some(core) = self.core.borrow().as_ref() {
                core.focus_win(win);
            }
        }
    }

    /// Detects panes whose bound grid has vanished (a `win_close`/`grid_destroy`)
    /// and collapses them from the tree, never emptying the tree.
    ///
    /// **This is also the drawer's only unbind path.** Hiding the drawer emits no
    /// intent at all (`wolf_core::layout` records why), so the vanished grid is the
    /// whole signal. The drawer is handled BEFORE the loop and separately from it,
    /// for three reasons, each of which is a bug if it is undone:
    ///
    /// - no [`PaneTree::remove`], because it was never a leaf;
    /// - no last-leaf guard, because that guard exists to keep the TREE non-empty
    ///   and the drawer is not in it;
    /// - and it is skipped by the loop rather than merely handled first, because a
    ///   drawer left in the list could trip the loop's `leaves().len() <= 1` `break`
    ///   and leave a genuinely closed editor pane on screen.
    ///
    /// A restart is a different matter and this function cannot help there: the dead
    /// Neovim's grid SURVIVES in the snapshot, so no pane looks closed. See
    /// [`Self::reset_after_restart`].
    fn detect_closes(&self) {
        let closed: Vec<PaneId> = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            let snap = core.read_snapshot();
            let panes = self.panes.borrow();
            panes
                .iter()
                .filter_map(|(id, p)| match p.grid.get() {
                    Some(g) if snap.grid(g).is_none() => Some(*id),
                    _ => None,
                })
                .collect()
        };
        if closed.is_empty() {
            return;
        }
        self.views.borrow_mut().retain(|id, _| !closed.contains(id));

        let closed_drawer = self.drawer.get().id().filter(|d| closed.contains(d));
        {
            let mut tree = self.tree.borrow_mut();
            let mut panes = self.panes.borrow_mut();
            if let Some(drawer_id) = closed_drawer {
                panes.remove(&drawer_id);
                // `clear()` also forgets the editor pane: a reopen costs one MRU hop
                // (`drawer_up_target` falls back), one less lifetime.
                self.clear_drawer();
            }
            for id in closed.iter().filter(|id| Some(**id) != closed_drawer) {
                // Never empty the tree (nvim guards last-window close, but be safe).
                if tree.leaves().len() <= 1 {
                    break;
                }
                tree.remove(*id);
                panes.remove(id);
            }
        }
        self.apply_zoom_event(ZoomEvent::PanesChanged);
        self.rebuild_pane_area();

        if self.active_pane.get().is_some_and(|a| closed.contains(&a)) {
            let first = self.tree.borrow().leaves().first().copied();
            self.set_active_pane(first);
        }
    }

    /// Applies `event` to [`Self::zoomed`] through [`pane_zoom::zoomed_after`], over the tree's
    /// leaves plus the open drawer, and answers whether the zoom changed. Rebuilds nothing:
    /// a caller that gets `true` rebuilds the pane area.
    fn apply_zoom_event(&self, event: ZoomEvent) -> bool {
        let mut panes = self.tree.borrow().leaves();
        panes.extend(self.drawer.get().id());
        let before = self.zoomed.get();
        let after = pane_zoom::zoomed_after(event, before, self.active_pane.get(), &panes);
        self.zoomed.set(after);
        after != before
    }

    /// Zoom Pane: zooms the active pane over the whole pane area, or unzooms, and rebuilds the
    /// pane area to match. A zoom moves Neovim's current window to the zoomed pane, so the
    /// pane on screen is the one typing reaches.
    fn toggle_zoom(&self) {
        if !self.apply_zoom_event(ZoomEvent::Toggle) {
            return;
        }
        if let Some(zoomed) = self.zoomed.get() {
            let win = self.panes.borrow().get(&zoomed).map(|p| p.win);
            if let Some(win) = win {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.focus_win(win);
                }
            }
        }
        self.rebuild_pane_area();
        self.queue_redraw();
    }

    /// Toggle Terminal: unzooms first unless the drawer is the zoomed pane, then asks core to
    /// open, focus or hide the drawer, exactly as unzoomed. The helper decides by Neovim's
    /// current window, which `update_active_pane` follows, so the view adds no check of its own.
    fn toggle_terminal(&self) {
        let drawer = self.drawer.get().id();
        if self.apply_zoom_event(ZoomEvent::ToggleTerminal { drawer }) {
            self.rebuild_pane_area();
            self.queue_redraw();
        }
        if let Some(core) = self.core.borrow().as_ref() {
            core.toggle_terminal();
        }
    }

    /// Resolves any pane whose grid is still pending via `grid_for_win`, sizing the
    /// newly bound grid to the pane's current allocation.
    fn resolve_pending_grids(&self) {
        let updates: Vec<(PaneId, u64, i32, i32)> = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            let snap = core.read_snapshot();
            let panes = self.panes.borrow();
            panes
                .iter()
                .filter_map(|(id, p)| {
                    if p.grid.get().is_some() {
                        return None;
                    }
                    let g = snap.grid_for_win(p.win)?;
                    Some((*id, g, p.area.width(), p.area.height()))
                })
                .collect()
        };
        // Every entry in `updates` is a pane whose grid transitioned None -> Some
        // this pass (the filter above requires `p.grid` was None and now resolves).
        let bound_any = !updates.is_empty();
        for (id, g, w, h) in updates {
            if let Some(p) = self.panes.borrow().get(&id) {
                p.grid.set(Some(g));
            }
            if let Some((grid, cols, rows)) = self.pending_resize(id, w, h) {
                if let Some(core) = self.core.borrow().as_ref() {
                    core.resize_grid(grid, cols, rows);
                }
            }
        }
        // A pane created with a pending grid was never parented; now bound, rebuild to insert it. Only
        // on change: a bound pane never re-enters `updates`, so this cannot loop.
        if bound_any {
            self.rebuild_pane_area();
        }
    }

    /// Refreshes the active pane from `active_win` (fallback: the pane owning the
    /// cursor's grid).
    ///
    /// Neovim's own move to another pane (`<C-w>w`, `:wincmd`) is a focus move, which unzooms
    /// and rebuilds the pane area. A window that resolves to no pane keeps the zoom. The wake
    /// that first resolves to [`Self::pending_restore_zoom`]'s pane re-zooms it first. Nothing
    /// changes while Neovim has not yet moved where a placed file's [`Self::pending_focus`] asked.
    fn update_active_pane(&self) {
        let (target, active_win) = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            let snap = core.read_snapshot();
            let panes = self.panes.borrow();
            let by_win = snap
                .active_win
                .and_then(|aw| panes.iter().find(|(_, p)| p.win == aw).map(|(id, _)| *id));
            let target = by_win.or_else(|| {
                panes
                    .iter()
                    .find(|(_, p)| p.grid.get() == Some(snap.cursor.grid))
                    .map(|(id, _)| *id)
            });
            (target, snap.active_win)
        };
        if let Some((pane, from)) = self.pending_focus.get() {
            // Neovim has not reported the move a placed file asked for: keep the pane it made active.
            if active_win == from && self.panes.borrow().contains_key(&pane) {
                return;
            }
            self.pending_focus.set(None);
        }
        let mut rezoomed = false;
        if let Some(leaf) = self
            .pending_restore_zoom
            .get()
            .filter(|l| target == Some(*l))
        {
            self.pending_restore_zoom.set(None);
            rezoomed = self.apply_zoom_event(ZoomEvent::Restore(leaf));
        }
        if self.apply_zoom_event(ZoomEvent::FocusMove { target }) || rezoomed {
            self.rebuild_pane_area();
        }
        if let Some(id) = target {
            if self.active_pane.get() != Some(id) {
                self.set_active_pane(Some(id));
            }
        }
    }

    /// Queues a redraw of every pane area and the cmdline strip.
    ///
    /// Every pane area means the drawer's too: it iterates `panes`, and
    /// [`Self::draw_pane`] resolves whatever grid a pane is bound to without ever
    /// looking at its buffer type, so a scripted Neovim terminal's grid paints through
    /// the same [`crate::paint`] seam an editor grid does. A terminal pane, whose
    /// window shows a core session, redraws on every wake as well, and its
    /// [`TerminalCanvas`] repaints only the rows the session's frame damaged.
    fn queue_redraw(&self) {
        {
            let panes = self.panes.borrow();
            for p in panes.values() {
                p.area.queue_draw();
            }
        }
        self.cmdline_area.queue_draw();
        self.toast_area.queue_draw();
        self.pum_area.queue_draw();
    }

    /// Unbinds the drawer and forgets the remembered editor pane
    /// ([`DrawerState::clear`]).
    ///
    /// Its callers are the places a pane set stops describing the live
    /// Neovim: the drawer's own window closing ([`Self::detect_closes`]), a restored
    /// layout replacing `panes` wholesale ([`Self::apply_layout_rebuild`]), and an
    /// in-place restart ([`Self::reset_after_restart`]). A `Cell` cannot be mutated
    /// through a method, so the copy-out/copy-back lives here once rather than three
    /// times.
    ///
    /// The tab's [`Self::drawer_share`] is deliberately untouched, so a drawer that
    /// closes, or a restart, keeps the size the user dragged it to.
    fn clear_drawer(&self) {
        let mut state = self.drawer.get();
        state.clear();
        self.drawer.set(state);
    }

    /// Re-applies this tab's [`DrawerShare`] to its drawer divider, if one is built. A
    /// no-op when no drawer is bound, which is the overwhelmingly common case.
    ///
    /// The divider's own `max-position` handler covers an allocation change while the
    /// tab is shown, but a background tab's divider is not allocated, and its first wake
    /// after a switch re-derives the divider from the share it kept.
    fn apply_drawer_frame(&self) {
        // Its own statement: the borrow must be gone before `set_position` re-enters the handlers.
        let divider = self.drawer_divider.borrow().clone();
        let Some((paned, guard)) = divider else {
            return;
        };
        reapply_drawer_divider(&paned, &guard, self.drawer_share.get());
    }

    /// Allocates the next pane id.
    fn alloc_pane_id(&self) -> PaneId {
        let id = self.next_pane_id.get();
        self.next_pane_id.set(id + 1);
        id
    }

    /// Returns the pane bound to window handle `win`, if any.
    fn pane_for_win(&self, win: i64) -> Option<PaneId> {
        self.panes
            .borrow()
            .iter()
            .find(|(_, p)| p.win == win)
            .map(|(id, _)| *id)
    }

    /// Sets the active pane and records it as the drawer bridge's most-recently-used
    /// EDITOR pane.
    ///
    /// The MRU is recorded HERE and nowhere else, so every route into a pane —
    /// intent, click, restore, `active_win` reconciliation — funnels through one
    /// place. [`DrawerState::record_active`] applies the rule: only a live tree LEAF
    /// that is not the drawer is remembered, which is what makes `<C-w>k` from the
    /// drawer able to leave it.
    ///
    /// The same funnel is §4's focus-change capture: the previous active pane, when it
    /// differs from `pane` and is still bound, is captured ([`Self::capture_view`]).
    /// [`Self::reset_after_restart`] sets `active_pane` directly, so a restart captures
    /// nothing from a dead Neovim's windows.
    fn set_active_pane(&self, pane: Option<PaneId>) {
        if let Some(previous) = self.active_pane.get().filter(|p| Some(*p) != pane) {
            self.capture_view(previous);
        }
        self.active_pane.set(pane);
        if let Some(pane) = pane {
            let is_leaf = self.tree.borrow().leaves().contains(&pane);
            let mut state = self.drawer.get();
            state.record_active(pane, is_leaf);
            self.drawer.set(state);
        }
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

    /// Paints the whole of pane `pane_id`: the editor background across the entire
    /// allocation, the statusbar strip's two lines of text, then its bound grid
    /// (fallback active grid) plus the cursor iff this pane owns the cursor's grid.
    ///
    /// The strip, the padding and the grid are all painted here rather than being
    /// separate widgets, and the background fill is why: the padding must be the
    /// EDITOR's background, a per-frame value out of the snapshot, whereas a GTK
    /// widget's background is theme-owned. See `notes/wolf-gnome/window-structure.md`.
    ///
    /// **`WolfCore::pane_status` must never be called from here**, and neither may
    /// `display_path` or `render_preview` — the same rule, for the same reason, over
    /// the three calls a preview pane adds. This function
    /// holds a `SnapshotReadGuard` for its whole body and `pane_status` takes
    /// `read_snapshot()` again internally; a re-entrant read can deadlock behind a
    /// queued writer (`shell.rs`'s borrow-discipline section). The strings come out
    /// of the per-pane cache [`Self::refresh_pane_state`] fills on the wake.
    ///
    /// **The grid clip is required, not decorative.** The resize round trip is
    /// asynchronous — GTK allocates, we call `resize_grid`, Neovim answers on a
    /// later flush — so `snap.grid(g)` can transiently be LARGER than the current
    /// allocation. Without the clip those extra rows paint into this pane's bottom
    /// padding and under the neighbouring pane's strip: the widget bounds are wider
    /// than the grid rectangle, so they do not bound the overflow.
    ///
    /// A terminal pane paints its session's frame through its [`TerminalCanvas`] into the
    /// grid rectangle, in place of the placeholder's grid and the Neovim cursor, with the
    /// thumb from the session's scrollbar. Its cursor takes the frame's style only in the
    /// active pane of a focused tab, and is hollow elsewhere. Its frame is read before the
    /// snapshot guard.
    ///
    /// The strip's clip bounds a long path to its own pane, and draws no ellipsis:
    /// ellipsizing needs a second Pango layout builder in the widget layer, which is
    /// exactly what `render.rs`'s one-glyph-path rule exists to prevent.
    fn draw_pane(&self, cr: &cairo::Context, pane_id: PaneId, size: (f64, f64), scale: f64) {
        // Top level of the draw family, not inside `wake`: GTK draws from the frame clock after the
        // wake handler returns (`frame_stats`'s module docs).
        let _guard = frame_metrics::scope(Bucket::DrawPane);
        let (width, height) = size;
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        // Read before the snapshot guard below, so the session's frame lock never nests in it.
        let frame = self
            .pane_terminal(pane_id)
            .and_then(|session| core.terminal_frame(session));
        // `read_snapshot` is a `parking_lot` `read_arc()` that copies nothing, so a
        // large `draw.read` is lock contention with the tokio writer, never copying.
        let read_start = frame_metrics::begin();
        let snap = core.read_snapshot();
        frame_metrics::end(Bucket::DrawRead, read_start);

        // The editor defaults, as `draw_cmdline` resolves them: the only colour source, since this
        // front-end takes no colour from the GTK theme.
        let style = snap.highlights.resolve(0);
        let fg = style.fg.unwrap_or(FALLBACK_FG);
        let bg = style.bg.unwrap_or(FALLBACK_BG);

        // The WHOLE allocation, so the strip band and all four padding gutters are
        // the editor's background rather than an unpainted or theme-coloured frame.
        cr.set_source_rgb(
            f64::from(bg.r) / RGB_MAX,
            f64::from(bg.g) / RGB_MAX,
            f64::from(bg.b) / RGB_MAX,
        );
        cr.rectangle(0.0, 0.0, width, height);
        cr.fill().expect("cairo pane background fill failed");

        // One borrow, one statement: `PaneStatus` is cloned out, and the full-width flag and preview
        // predicate come with it, so paint rect, click rect, strip and grid agree within a frame.
        let (grid_id, status, full_width, is_preview) = {
            let panes = self.panes.borrow();
            panes.get(&pane_id).map_or_else(
                || (None, wolf_core::pane_status("", None, None), false, false),
                |p| {
                    (
                        p.grid.get(),
                        p.status.borrow().clone(),
                        p.full_width.get(),
                        p.preview.borrow().is_some(),
                    )
                },
            )
        };
        let rect = self.pane_grid_rect_for(width, height, self.pane_cap(full_width));
        let text =
            statusbar_layout::statusbar_text(fg, bg, self.active_pane.get() == Some(pane_id));

        // The whole strip, save to restore. Recorded for a PREVIEW pane too, which
        // is why `count(draw.status) >= count(draw.grid)`.
        let status_start = frame_metrics::begin();
        cr.save().expect("cairo save failed before the statusbar");
        cr.rectangle(0.0, 0.0, width, self.statusbar.height);
        cr.clip();
        let primary_font = if text.primary_bold {
            &self.statusbar_primary_bold
        } else {
            &self.statusbar_primary
        };
        // `rect.x` and not a separate inset: the strip's text and the grid's text
        // share ONE origin by construction (see `editor_inset`'s module docs).
        draw_text_line(
            cr,
            primary_font,
            rect.x,
            self.statusbar.primary_line_top,
            &status.filename,
            text.primary,
        );
        // An unnamed buffer has no path line at all, rather than a blank one that still
        // consumes its box.
        if !status.display_path.is_empty() {
            draw_text_line(
                cr,
                &self.statusbar_secondary,
                rect.x,
                self.statusbar.secondary_line_top,
                &status.display_path,
                text.secondary,
            );
        }
        cr.restore()
            .expect("cairo restore failed after the statusbar");
        frame_metrics::end(Bucket::DrawStatus, status_start);

        if let Some(frame) = frame.as_deref() {
            // The session's cells replace the placeholder's grid and the Neovim cursor.
            if let Some(p) = self.panes.borrow().get(&pane_id) {
                let mut canvas = p.canvas.borrow_mut();
                let canvas = canvas.get_or_insert_with(TerminalCanvas::new);
                canvas.update(cr, frame, &self.metrics, scale);
                let focused = self.tab_focused.get() && self.active_pane.get() == Some(pane_id);
                canvas.paint(cr, rect, frame, &self.metrics, focused);
            }
            let viewport = scrollbar::terminal_viewport(frame.scrollbar);
            if let Some(thumb) = scrollbar::scrollbar_thumb(width, rect, viewport) {
                fill_thumb(cr, thumb, bg);
            }
            return;
        }

        // A preview skips exactly the grid and the thumb; background and strip paint as for an editor.
        // The web view scrolls itself. See notes/wolf-gnome/window-structure.md
        if !is_preview {
            cr.save().expect("cairo save failed before the grid");
            cr.rectangle(rect.x, rect.y, rect.w, rect.h);
            cr.clip();
            // Translating the context covers every origin `paint` and `draw_cursor`
            // compute, which is what leaves both of them unchanged.
            cr.translate(rect.x, rect.y);
            let grid = grid_id
                .and_then(|g| snap.grid(g))
                .unwrap_or_else(|| snap.active_grid());
            // The grid paint alone, never recorded for a preview. No per-cell bucket in `render::paint`:
            // two clock reads per cell cost more than the thing measured.
            let grid_start = frame_metrics::begin();
            paint(cr, grid, &snap.highlights, &self.metrics);
            frame_metrics::end(Bucket::DrawGrid, grid_start);
            if let Some(g) = grid_id {
                if snap.cursor.grid == g {
                    draw_cursor(cr, &snap, &self.metrics);
                }
            }
            cr.restore().expect("cairo restore failed after the grid");

            // Outside the grid clip: the thumb lives in the right padding gutter. `Snapshot::windows` is
            // keyed by grid id, so an unbound pane gets no thumb.
            let viewport = grid_id
                .and_then(|g| snap.windows.get(&g))
                .map(|w| w.viewport);
            if let Some(thumb) = viewport.and_then(|v| scrollbar::scrollbar_thumb(width, rect, v)) {
                fill_thumb(cr, thumb, bg);
            }
        }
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
    /// cmdline spans the width and nvim's overall layout tracks the window.
    ///
    /// **Deliberately the un-inset [`grid_size_for`], not
    /// [`Self::pane_grid_size`].** Grid 1 is not a pane: it covers the whole editor
    /// area, so with N panes there is no single statusbar strip to subtract and no
    /// one set of padding gutters. Under `ext_multigrid` every window grid is sized
    /// independently by `resize_grid`, which makes this size advisory (`&columns` /
    /// `&lines`), so the bare division is both the status quo and the only
    /// arithmetically meaningful answer here. A reader who greps `grid_size_for`,
    /// finds three call sites and sees two changed is looking at this one.
    fn resize_global(&self) {
        let width = self.pane_area.width();
        let height = self.pane_area.height() + self.cmdline_area.height();
        if width <= 0 || height <= 0 {
            return;
        }
        let (cols, rows) = grid_size_for(width, height, self.metrics.cell_w, self.metrics.cell_h);
        if let Some(core) = self.core.borrow().as_ref() {
            core.resize(cols, rows);
        }
    }

    /// Click-to-focus: focus the clicked pane's Neovim window, mark it active, and
    /// park GTK keyboard focus on the PERSISTENT cmdline strip.
    ///
    /// Reached from an area's primary press ([`Self::on_pane_press`]) and from a press in
    /// a preview's page, through the web view's click gesture that
    /// [`Self::sync_preview_view`] connects.
    ///
    /// The GTK focus target is deliberately the cmdline strip and NOT the pane's own
    /// `DrawingArea`. Pane areas are ephemeral — `detect_closes` destroys one as soon
    /// as its Neovim window closes — and GTK does not hand focus back when the focus
    /// widget is destroyed, so the toplevel is left with no focus widget and
    /// window-level key dispatch dies outright (keys stop reaching BOTH nvim and the
    /// `wolf-gnome` chord controller). Focusing the strip instead is the same
    /// focus-return contract [`PaneHandle::cmdline_widget`] already gives the picker
    /// and the file tree, and it still pulls focus out of the sidebar list on a
    /// click. See `notes/wolf-gnome/window-structure.md`.
    fn on_pane_clicked(&self, pane_id: PaneId) {
        let win = self.panes.borrow().get(&pane_id).map(|p| p.win);
        if let Some(win) = win {
            if let Some(core) = self.core.borrow().as_ref() {
                core.focus_win(win);
            }
        }
        self.set_active_pane(Some(pane_id));
        self.cmdline_area.grab_focus();
    }

    /// Rebuilds `pane_area`'s child widget tree from the current [`PaneTree`],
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
            let panes = self.panes.borrow();
            let bound: Vec<PaneId> = panes.keys().copied().collect();
            let alone =
                pane_zoom::shown_alone(self.zoomed.get(), &bound).and_then(|id| panes.get(&id));
            let divider = if let Some(zoomed) = alone {
                // No paned while zoomed: none can write a weight or the share, and the unzoom
                // rebuild derives every position afresh from the tree and the share.
                self.pane_area.append(&zoomed.host);
                None
            } else {
                let layout = self.tree.borrow().layout();
                let ctx = BuildCtx {
                    panes: &panes,
                    tree: &self.tree,
                };
                let editor = build_layout_widget(&layout, &ctx, &[]);
                if let Some(widget) = &editor {
                    widget.set_hexpand(true);
                    widget.set_vexpand(true);
                }
                // The one place the widget tree knows the drawer: the end child of a paned under the tree.
                let host = self
                    .drawer
                    .get()
                    .id()
                    .and_then(|id| panes.get(&id))
                    .map(|p| p.host.clone().upcast::<gtk::Widget>());
                match (editor, host) {
                    (Some(editor), Some(host)) => {
                        let (paned, guard) = build_drawer_paned(&editor, &host, &self.drawer_share);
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
    }

    /// Resets the pane view to its pre-first-pane state after a SUCCESSFUL in-place
    /// Neovim restart, so the next render wake re-creates the first pane against
    /// the FRESH nvim's window and grid. See
    /// [`PaneHandle::reset_after_restart`] for why this is load-bearing rather
    /// than cosmetic.
    fn reset_after_restart(&self) {
        // Before the panes go: core rescans the file tree on a terminal's focus loss.
        self.sync_terminal_focus(false);
        self.terminal_sizers.borrow_mut().clear();
        self.sent_terminal_sizes.borrow_mut().clear();
        *self.tree.borrow_mut() = PaneTree::new(FIRST_PANE_ID);
        self.panes.borrow_mut().clear();
        self.next_pane_id.set(FIRST_PANE_ID);
        self.active_pane.set(None);
        self.pending_terminal_restore.borrow_mut().take();
        // The drawer is not in `panes`, so only this drops its id, before the fresh grids arrive.
        // A stale id would block reopening it for the session.
        self.clear_drawer();
        self.zoomed.set(None);
        self.views.borrow_mut().clear();
        self.pending_drawer_restore.set(None);
        self.pending_restore_zoom.set(None);
        self.pending_focus.set(None);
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
    /// strip) for placement in the app's editor overlay.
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

    /// The message toast surface, for placement in the app's editor overlay.
    ///
    /// An overlay child rather than a taller strip, because the strip's height is
    /// subtracted from the pane area: a strip that grew with its content would issue
    /// a `resize_grid` on every message.
    #[must_use]
    pub fn toast_widget(&self) -> gtk::DrawingArea {
        self.inner.toast_area.clone()
    }

    /// The completion popup surface, for placement in the app's editor overlay.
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

    /// Queues a saved tab, as `wolf_core::app_state::restored_tab` rewrote it, to be
    /// realized ONCE, on the first wake at which a window grid exists.
    ///
    /// Called from `tab_view::TabsHandle::open_tab` before `present()`, with the
    /// tab carried on that tab's `state_seam::TabPlan`. It cannot be applied here: no Neovim
    /// window has appeared yet, so there is nothing to rebuild from. See
    /// [`PaneInner::consume_pending_layout`] for the three outcomes.
    pub fn request_layout_rebuild(&self, restored: TabContent) {
        *self.inner.pending_layout.borrow_mut() = Some(restored);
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

    /// The `target_win` Preview (`prefer` [`Side::Right`]) or Edit ([`Side::Left`]) in
    /// Another Pane passes to core, chosen by [`other_pane_seam::target`] over this tab's
    /// pane tree. `Some(0)` asks core to split, and `None` is a no-op: the active pane is
    /// not an editor pane of the tree.
    #[must_use]
    pub fn other_pane_target(&self, prefer: Side) -> Option<i64> {
        self.inner.other_pane_target(prefer)
    }

    /// Reports terminal focus through `terminal_focus`: the active pane's session holds it
    /// while `focused`, and a change reports the loss before the gain. The same focus picks
    /// which terminal pane paints its cursor in the frame's style; every other one is hollow.
    pub fn sync_terminal_focus(&self, focused: bool) {
        self.inner.sync_terminal_focus(focused);
    }

    /// Asks the first wake with a pane to show a new session running `command` in the
    /// active pane's window. The [`SMOKE_TERMINAL_ENV`] hook's only entry.
    pub fn request_terminal(&self, command: TerminalCommand) {
        *self.inner.pending_terminal.borrow_mut() = Some(command);
    }

    /// Resets the pane view to its pre-first-pane state after a SUCCESSFUL in-place
    /// Neovim restart ([`crate::shell::AppShell`] calls this from its restart
    /// orchestration). The next render wake re-creates the first pane against the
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
    /// Destroying the old area and letting [`PaneInner::ensure_initial_pane`]
    /// create a new one means GTK allocates a FRESH widget (whose recorded size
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
    ///   Tier-1 file set is. Do not confuse this with the QUIT/RELAUNCH case,
    ///   which the layout persistence in this module's "Layout persistence"
    ///   section DOES restore: that path reads a saved tree out of the store
    ///   at launch, whereas an in-place restart has no saved tree to read and
    ///   deliberately rebinds a single fresh pane. Restoring the split layout
    ///   (and cursor/scroll position) across a RESTART remains out of scope.
    pub fn reset_after_restart(&self) {
        self.inner.reset_after_restart();
    }

    /// Zoom Pane: shows the active pane alone over this tab's pane area, or restores the
    /// whole layout. A no-op with one pane and no drawer. The other panes stay bound and
    /// live, and the tree's weights and the drawer's share are untouched.
    pub fn toggle_zoom(&self) {
        self.inner.toggle_zoom();
    }

    /// Toggle Terminal on this tab: unzooms first unless the drawer is the zoomed pane, then
    /// opens, focuses or hides the drawer through `WolfCore::toggle_terminal`.
    pub fn toggle_terminal(&self) {
        self.inner.toggle_terminal();
    }

    /// Whether this tab's terminal drawer is open, which a restart captures before it
    /// drops every window.
    #[must_use]
    pub fn drawer_is_open(&self) -> bool {
        self.inner.drawer.get().id().is_some()
    }

    /// Queues `path`, a file opened from outside Wolf, for this tab's next ready wake, which
    /// places it by `specs/cli-and-file-open.md` §5.2 ([`PaneInner::run_pending_file_opens`]).
    /// `path` is in [`wolf_core::OpenTarget::File`]'s form; a missing file opens as a new
    /// buffer. `wait`, a `wolf --wait` for it, goes to this tab's core once the file is placed.
    /// The caller wakes the tab.
    pub fn open_file(&self, path: PathBuf, wait: Option<OpenWait>) {
        self.inner
            .pending_file_opens
            .borrow_mut()
            .push_back((path, wait, None));
    }

    /// Whether this tab's terminal drawer is its active pane.
    #[must_use]
    pub fn drawer_is_active(&self) -> bool {
        let drawer = self.inner.drawer.get().id();
        drawer.is_some() && drawer == self.inner.active_pane.get()
    }

    /// Queues `path`, chosen in the picker, the sidebar or the open dialog, as
    /// [`PaneHandle::open_file`] queues a file with no wait, opening it at `at` when given.
    /// The caller wakes the tab.
    pub fn open_picked(&self, path: PathBuf, at: Option<(u64, u64)>) {
        self.inner
            .pending_file_opens
            .borrow_mut()
            .push_back((path, None, at));
    }

    /// Hands this tab the terminal restore a crash-restart computed, replacing any earlier
    /// one; the first wake with a pane runs it. The shell calls it after
    /// [`PaneHandle::reset_after_restart`], which drops any pending request.
    pub fn request_terminal_restore(&self, steps: Vec<TerminalRestore>) {
        *self.inner.pending_terminal_restore.borrow_mut() = Some(steps);
    }
}

/// Builds the pane view (container, pane area host, cmdline strip) and returns a
/// [`PaneHandle`]. No panes exist until the first window grid appears on a wake.
///
/// `drawer_share` seeds this tab's own share, which only this tab's drawer divider moves.
#[must_use]
pub fn build(
    core: &Rc<RefCell<Option<WolfCore>>>,
    metrics: &Rc<CellMetrics>,
    drawer_share: DrawerShare,
) -> PaneHandle {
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
        tree: Rc::new(RefCell::new(PaneTree::new(FIRST_PANE_ID))),
        panes: RefCell::new(HashMap::new()),
        next_pane_id: Cell::new(FIRST_PANE_ID),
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
        active_pane: Cell::new(None),
        drawer: Cell::new(DrawerState::new()),
        drawer_share: Rc::new(Cell::new(drawer_share)),
        drawer_divider: RefCell::new(None),
        zoomed: Cell::new(None),
        pending_layout: RefCell::new(None),
        views: RefCell::new(HashMap::new()),
        pending_drawer_restore: Cell::new(None),
        pending_restore_zoom: Cell::new(None),
        preview_coalescer: RefCell::new(PreviewCoalescer::new()),
        terminal_sizers: RefCell::new(BTreeMap::new()),
        sent_terminal_sizes: RefCell::new(BTreeMap::new()),
        reported_focus: Cell::new(None),
        tab_focused: Cell::new(false),
        pending_terminal: RefCell::new(None),
        pending_terminal_restore: RefCell::new(None),
        pending_file_opens: RefCell::new(VecDeque::new()),
        pending_focus: Cell::new(None),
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

/// Draws the mode-aware cursor at the snapshot's cursor cell (moved from `app.rs`).
///
/// The shape follows the current mode's [`CursorShape`] (block in normal mode, a
/// thin bar otherwise). The fill is opaque and contrasting via
/// [`cursor::cursor_colors`]; for a block cursor the glyph is redrawn inverted.
fn draw_cursor(cr: &cairo::Context, snap: &Snapshot, metrics: &CellMetrics) {
    let mode = snap.mode_infos.get(snap.cursor.mode_idx);
    let shape = mode.map_or(CursorShape::Block, |m| m.shape);
    let pct = mode.and_then(|m| m.cell_percentage);

    let (fill, glyph) = cursor::cursor_colors(snap);

    let cell_x = snap.cursor.col as f64 * metrics.cell_w;
    let cell_y = snap.cursor.row as f64 * metrics.cell_h;
    let (x, y, w, h) =
        cursor::cursor_rect(shape, cell_x, cell_y, metrics.cell_w, metrics.cell_h, pct);

    cr.set_source_rgb(
        f64::from(fill.r) / RGB_MAX,
        f64::from(fill.g) / RGB_MAX,
        f64::from(fill.b) / RGB_MAX,
    );
    cr.rectangle(x, y, w, h);
    cr.fill().expect("cairo cursor fill failed");

    if shape == CursorShape::Block {
        if let Some(cell) = snap.active_grid().cell(snap.cursor.row, snap.cursor.col) {
            if !cell.text.is_empty() {
                let style = snap.highlights.resolve(cell.hl_id);
                draw_glyph(cr, metrics, cell_x, cell_y, &cell.text, glyph, &style);
            }
        }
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
/// Shared by the two places that ask the desktop to open something: this module's
/// [`PaneInner::on_preview_link`], for an `http`, `https` or `mailto` link a user
/// clicked inside a preview ([`crate::preview_link::PreviewLink::OpenExternally`]), and
/// `shell::AppShell::preview_in_browser`, for core's loopback address. One function
/// rather than two because the failure report is the whole observable behaviour
/// on a host with no browser, and two copies would drift into two different
/// reports for the same failure. It lives here rather than in a module of its
/// own because `shell` already depends on `pane_view`, so the direction stays
/// acyclic.
///
/// `what` names the caller in the reported line, which is what tells the two apart
/// in a captured stderr log. The launch is ASYNCHRONOUS: `launch` returns as soon as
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

/// Fills the scrollbar thumb in its colour over the editor background `bg`.
fn fill_thumb(cr: &cairo::Context, thumb: scrollbar::ScrollbarThumb, bg: Rgb) {
    let c = scrollbar::scrollbar_thumb_color(bg);
    cr.set_source_rgb(
        f64::from(c.r) / RGB_MAX,
        f64::from(c.g) / RGB_MAX,
        f64::from(c.b) / RGB_MAX,
    );
    cr.rectangle(thumb.x, thumb.y, thumb.w, thumb.h);
    cr.fill().expect("cairo scrollbar thumb fill failed");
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

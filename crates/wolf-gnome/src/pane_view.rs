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
//! pixel-to-grid conversion in this file therefore routes through
//! [`crate::editor_inset`] — the resizer subtracts the chrome before dividing, and
//! the pointer paths translate a pane-local point into grid-local space before
//! [`cell_at`]. The strip's own rulebook is [`crate::statusbar_layout`].
//!
//! ## Cmdline strip
//!
//! Under `ext_multigrid` the command line, `/`-search, and messages live outside the
//! window grids the panes paint. Three surfaces make them visible again, each painted
//! NATIVELY from one folded field of the snapshot. The [`PaneInner::cmdline_area`] is
//! a one-row `DrawingArea` along the bottom, and it paints [`Snapshot::cmdline`]
//! ALONE ([`PaneInner::draw_cmdline`]). It never reads grid 1: `ext_messages`
//! implicitly enables `ext_cmdline` and sets `cmdheight=0`, so grid 1 is EMPTY and
//! painting its last row would draw nothing.
//!
//! The other two are overlay surfaces above the strip, handed to `app.rs` for
//! placement by [`PaneHandle::toast_widget`] / [`PaneHandle::pum_widget`]:
//! [`PaneInner::toast_area`] paints [`Snapshot::toast`] ([`PaneInner::draw_toast`])
//! and [`PaneInner::pum_area`] paints [`Snapshot::pum`] ([`PaneInner::draw_pum`]).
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
//! A user's DIVIDER DRAG feeds the save half. [`install_paned_position`] writes the
//! dragged `gtk::Paned` position back into the tree's weights through
//! [`PaneTree::set_divider_fraction`], which is what puts it on the save path at
//! all: the encoder copies whatever weights the tree holds, so a drag left in the
//! widget alone would never be persisted and would not survive the next
//! re-allocation either.
//!
//! Those divider closures capture the tree as an `Rc<RefCell<PaneTree>>` rather
//! than a `Weak<PaneInner>`, and that is deliberate. The tree is all they need, and
//! the ownership edges run `PaneInner` -> `container` -> paned -> closure -> tree
//! and `PaneInner` -> tree, with none back to `PaneInner` — so there is no cycle to
//! break and no upgrade that can fail mid-drag. Do not "correct" it to a `Weak`.
//!
//! ## Mouse and scroll
//!
//! Each pane area carries THREE pointer controllers, all of them thin glue over the
//! pure [`crate::mouse`] and [`crate::cell_at`] seams:
//!
//! 1. A `gtk::GestureDrag` (every button; an editor pane acts on the primary alone)
//!    for the whole press -> drag -> release sequence. ONE gesture, not a
//!    `GestureClick` plus something else: a gesture takes an implicit grab on the
//!    sequence and keeps delivering after the
//!    pointer leaves the widget, which is what makes drag-past-the-edge selection
//!    work (`EventControllerMotion` stops at the widget edge). Press calls
//!    [`PaneInner::on_pane_clicked`] FIRST and only then `send_mouse(Press)` —
//!    `focus_win` and `send_mouse` ride the SAME ordered input channel, so that
//!    ordering is guaranteed by construction. The press also PINS the target grid in
//!    `drag_grid`, and every subsequent drag/release event targets that pinned grid,
//!    so a drag that wanders into another pane still edits the pane it started in —
//!    and it pins the GDK BUTTON NUMBER in `drag_button` the same way, replayed for
//!    every later callback of the sequence. The MODIFIERS, by contrast, are re-read
//!    LIVE each time; see [`PaneInner::send_pane_mouse`] for why the two are
//!    treated differently. Drag is forwarded UNCONDITIONALLY on every callback (no
//!    throttling, no "changed cell" dedupe).
//! 2. A `gtk::EventControllerScroll` with `VERTICAL` only (not `DISCRETE`, so the
//!    accumulation stays in our own tested seam; not `BOTH_AXES`, because horizontal
//!    scroll is not handled). It keeps ONE [`crate::mouse::PaneScroll`] per pane —
//!    the carried remainder AND the grid it belongs to, as one pure value, so the
//!    reset-on-grid-change rule is unit-tested instead of living in this file — and
//!    emits that many discrete `ScrollEvent`s. **Scrolling never changes focus** —
//!    no `focus_win`, no `set_active_pane`, no `grab_focus`.
//! 3. A `gtk::EventControllerMotion` whose ONLY job is to record the last
//!    widget-local pointer position, because GTK's `scroll` signal carries no
//!    coordinates and the scroll handler needs a cell.
//!
//! Over a terminal pane all three send to its session instead: the press, drag and
//! release of the primary, middle and secondary buttons, at the session's cell pixels
//! ([`crate::terminal::geometry::pointer_pixels`]); one `terminal_scroll` per wheel
//! event carrying the whole step count; and, while the program tracks the mouse,
//! buttonless motion. Only the primary press focuses the pane.
//!
//! A preview's page, which spans its pane below the strip, gutters and side margins
//! included, is not its area's but its web view's, which WebKit's own click gesture
//! claims in the bubble phase, so the area's gesture never sees a press there.
//! The view therefore carries one more controller, a primary-button
//! `gtk::GestureClick` in the CAPTURE phase whose press runs
//! [`PaneInner::on_pane_clicked`], exactly as a strip press does. It sends Neovim no
//! mouse event: the pointer is over the page, not the scratch buffer's grid, and with
//! WebKit owning the sequence no drag or release would follow a forwarded press. It
//! NEVER claims the sequence, because a claim stops the press before WebKit sees it,
//! and the link click and the drag selection go with it.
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
//! While the picker or the empty state is up, the pointer picks the overlay child
//! rather than a pane `DrawingArea`, so none of these controllers run — no
//! `is_open()` guard is needed here (do not add one).
//!
//! ## Focus: the pane areas are deliberately NOT focus targets
//!
//! Pane `DrawingArea`s are ephemeral — `detect_closes` destroys one whenever its
//! Neovim window closes — so they are never made focusable and nothing ever calls
//! `grab_focus` on them. GTK keyboard focus stays on the persistent
//! [`PaneInner::cmdline_area`], which is the focus-return target
//! [`PaneHandle::cmdline_widget`] already documents for the picker and the tree.
//! See `crates/wolf-gnome/src/README.md` for the defect this prevents.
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
use std::time::Instant;

use adw::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: that glob re-exports `gtk::prelude::*`, which collides
// with `adw::prelude::*` and makes every `WidgetExt` method ambiguous.
use webkit6::prelude::{PolicyDecisionExt, WebViewExt};

use wolf_core::app_state::{Node, TabContent};
use wolf_core::{
    CursorShape, InputEvent, LayoutIntent, MouseAction, MouseButton, MouseEvent, OpenWait,
    PaneStatus, PreviewInfo, Rgb, ScrollEvent, Snapshot, SplitOrientation, TerminalCommand,
    TerminalId, TerminalMouseEvent, TerminalMouseKind, TerminalScrollEvent, TerminalTarget,
    ToastChunk, WindowCursor, WolfCore,
};

use crate::cmdline_ui::{self, PumView, ToastView};
use crate::drawer::{self, DrawerShare, DrawerState};
use crate::editor_inset::{self, ColumnCap, GridRect, EDITOR_PADDING_PX};
use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::geometry;
use crate::layout::{Orientation, PaneId, PaneLayout, PaneTree};
use crate::liveness_ui::TerminalRestore;
use crate::mouse::{self, PaneScroll, ScrollAccumulator};
use crate::open_request::{self, Placement};
use crate::other_pane_seam::{self, Side, Target};
use crate::pane_layout::{self, LiveLayout, PaneView};
use crate::pane_zoom::{self, RestoreTarget, RestoreTargets, ZoomEvent};
use crate::preview_coalescer::{PreviewCoalescer, RenderDecision};
use crate::preview_link::{self, PreviewLink};
use crate::preview_ui::{self, DocumentUpdate, PreviewFilePress, PreviewLoad};
use crate::preview_width;
use crate::ready_seam;
use crate::render::{draw_cells, draw_glyph, draw_text_line, FALLBACK_BG, FALLBACK_FG};
use crate::scrollbar;
use crate::state_seam;
use crate::statusbar_layout::{
    self, StatusbarLayout, STATUSBAR_LINE_GAP, STATUSBAR_VERTICAL_PADDING,
};
use crate::terminal::canvas::TerminalCanvas;
use crate::terminal::geometry::{self as terminal_geometry, TerminalSize};
use crate::terminal::input as terminal_input;
use crate::terminal::SMOKE_TERMINAL_ENV;
use crate::{cell_at, cursor, grid_size_for, paint, CellMetrics};

/// The id of the first (root) pane. The [`PaneTree`] is constructed with this as
/// its root leaf, so the first bound pane reuses it (no `split` needed).
const FIRST_PANE_ID: PaneId = 1;

/// The lowest grid id that is an editor WINDOW grid. Grid 1 is the outer/global
/// grid (cmdline + messages); window content lives on grids `>= 2`.
const MIN_WINDOW_GRID: u64 = 2;

/// The `target_win` that is core's request to split rather than to reuse a named window.
const SPLIT_TARGET_WIN: i64 = 0;

/// Height of the cmdline strip, in grid rows.
const CMDLINE_STRIP_ROWS: f64 = 1.0;

/// Width of the command-line caret, in pixels.
const CMDLINE_CARET_WIDTH: f64 = 2.0;

/// Width of the edge drawn around the toast and the completion popup, in pixels.
const SURFACE_EDGE_PX: f64 = 1.0;

/// How far the surfaces' edge is blended from the editor background towards its
/// foreground. Low enough to read as a separator rather than as content.
const SURFACE_EDGE_ALPHA: f64 = 0.35;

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
    /// The root style ([`preview_width::root_style`]) the view's page carries or was last
    /// sent, or empty for none. It belongs to the view and is cleared beside `head_len`.
    root_style: RefCell<String>,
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

/// One pane whose preview document has to be re-rendered on this pass, with
/// everything the render and the load need — all of it read in ONE `panes` borrow.
///
/// A named value rather than a `(PaneId, PreviewLoad)` tuple in
/// [`PaneInner::run_preview_render_pass`], following the file's own [`PaneJoin`] /
/// [`PaneState`] precedent. The four fields are read at the SAME INSTANT, and that is the whole
/// reason the load strategy is decided here rather than at the load: `update`
/// depends on `loaded` and on whether a fragment is pending, and both can move
/// between the borrow and the blocking `render_preview` that follows it.
struct DueRender {
    /// The pane to load into.
    id: PaneId,
    /// The `(source_bufnr, source_tick)` pair being rendered, recorded as `loaded`
    /// once the document is on screen.
    load: PreviewLoad,
    /// The source file's absolute path, for [`preview_link::file_uri_for`]. Empty
    /// for a nameless buffer, which is exactly the case that yields no base URI.
    source_path: String,
    /// Whether this document may be swapped in place or must go through a full
    /// `load_html` ([`preview_ui::document_update`]).
    update: DocumentUpdate,
}

/// A mouse/scroll target: a grid id, that grid's LIVE dimensions read from the
/// snapshot at the moment the event is handled, and the pane-local rectangle the
/// grid paints into.
///
/// The four fields travel together everywhere (`cell_at` needs the dims, the
/// translation needs the rect, the `MouseEvent`/`ScrollEvent` needs the id), so
/// they are one value — which also keeps `send_pane_mouse` under clippy's
/// argument-count threshold without an `#[allow]`.
#[derive(Clone, Copy)]
struct GridTarget {
    /// The Neovim grid the event targets. Always a WINDOW grid (`>= 2`).
    grid: u64,
    /// That grid's live column count.
    cols: u16,
    /// That grid's live row count.
    rows: u16,
    /// The pane-local rectangle this grid paints into, derived from the pane's
    /// CURRENT allocation. Pointer coordinates arrive pane-local and are
    /// translated through [`editor_inset::grid_local`] before [`cell_at`], so a
    /// click in the statusbar strip or a padding gutter still names a real cell.
    grid_rect: GridRect,
}

/// The pane view's shared, interior-mutable state. All access is on the single GTK
/// main thread, so `Cell`/`RefCell` (not a `Mutex`) suffices.
struct PaneInner {
    /// The pure pane-layout tree (split/remove/neighbour geometry).
    ///
    /// Shared by `Rc` because the divider closures [`install_paned_position`]
    /// installs need it and nothing else. See this module's "Layout persistence"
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
    /// `toast_lines`, nor [`cmdline_ui::carried_scroll`] — so a sub-threshold
    /// remainder left by one message counts toward the first step on the next. It is
    /// bounded by one threshold and self-correcting, which is why it is left alone.
    ///
    /// [`refresh_message_surfaces`]: PaneInner::refresh_message_surfaces
    toast_scroll_acc: Cell<ScrollAccumulator>,
    /// The toast's line count on the previous wake, for
    /// [`cmdline_ui::carried_scroll`].
    toast_lines: Cell<usize>,
    /// Whether the previous wake's toast was an unanswered `confirm` prompt, for
    /// [`cmdline_ui::prompt_answered`].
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
                TerminalRestore::Drawer => core.toggle_terminal(),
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

    /// Creates the first pane (reusing [`FIRST_PANE_ID`], the tree root) once the
    /// active window's grid (`>= 2`) appears. No-op once any pane exists.
    fn ensure_initial_pane(self: &Rc<Self>) {
        if !self.panes.borrow().is_empty() {
            return;
        }
        let win_grid = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            pick_initial_window(&core.read_snapshot())
        };
        let Some((win, grid)) = win_grid else {
            return;
        };
        let id = self.alloc_pane_id();
        let area = self.make_pane_area(id);
        self.panes
            .borrow_mut()
            .insert(id, PaneWidgets::new(win, Some(grid), area));
        self.rebuild_pane_area();
        self.set_active_pane(Some(id));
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
    /// the ordered input channel; the zoom and focus then wait in
    /// [`Self::pending_drawer_restore`] for the drawer's bind. Otherwise a pane zoom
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
        if drawer_open {
            let focus_win = focus.and_then(|id| self.panes.borrow().get(&id).map(|p| p.win));
            if let Some(core) = self.core.borrow().as_ref() {
                core.toggle_terminal();
                if let Some(win) = focus_win {
                    core.focus_win(win);
                }
            }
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
    ///    see `shell.rs`'s "never call a `block_on_rpc` on the restart path" rule. A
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
        // Defensive, and unreachable: both callers run at launch, before any drawer can open, and the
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
    /// Its three callers are the three places a pane set stops describing the live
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

    /// Brings every pane's web view into line with its preview state: creates or
    /// removes the view and frames it on this wake, then puts the RENDER half —
    /// re-loading the panes whose bound source moved — through
    /// [`Self::request_preview_render`], which may defer it.
    ///
    /// Called from [`Self::on_render_wake`] AFTER [`Self::refresh_pane_state`], which
    /// is what fills `preview` and `current_load`, and BEFORE [`Self::sync_pane_grids`];
    /// and from [`Self::apply_layout_rebuild`] after its own `refresh_pane_state`, for
    /// the same reason that path re-runs the other per-wake steps.
    ///
    /// **Nothing on this path may be gated on `Snapshot::seq`.** The `wolf_preview`
    /// and `wolf_markdown_dirty` notifications that carry a preview's source and its
    /// `changedtick` fire the wake WITHOUT bumping `seq`, so a `seq` gate would
    /// suppress every reload this function exists to issue.
    fn refresh_previews(self: &Rc<Self>) {
        let ids: Vec<PaneId> = self.panes.borrow().keys().copied().collect();
        for id in &ids {
            self.sync_preview_view(*id);
            self.apply_preview_frame(*id);
        }
        self.request_preview_render();
    }

    /// Puts one render request through [`PreviewCoalescer`]: renders inline on the
    /// leading edge, and otherwise arms the one-shot that carries the burst's
    /// trailing edge.
    ///
    /// Asking [`Self::any_preview_due`] BEFORE the coalescer is what keeps a timer
    /// off the wake path entirely while the user types with no preview open: a
    /// request on every wake would arm one continuously for nothing.
    fn request_preview_render(self: &Rc<Self>) {
        // `render_preview` blocks the main thread, so it takes the presses' liveness gate. A refusal
        // touches no coalescer state. See notes/wolf-gnome/crash-and-stall-recovery.md
        let liveness = {
            let core_ref = self.core.borrow();
            core_ref.as_ref().map(WolfCore::liveness)
        };
        if !preview_ui::may_render(liveness) {
            return;
        }
        if !self.any_preview_due() {
            return;
        }

        // Own statement: edition 2021 keeps a `match` scrutinee's temporary alive, so the `Render` arm's
        // re-borrow would double-borrow panic (as in `tree_view::TreeInner::refresh_coalesced`).
        let decision = self.preview_coalescer.borrow_mut().request(Instant::now());
        match decision {
            RenderDecision::Render => self.run_preview_render_pass(),
            RenderDecision::Arm { generation, delay } => {
                // A `Weak`, like the sidebar's armed refresh: a queued fire must not
                // keep this tab's pane view alive past the page that owns it.
                let weak = Rc::downgrade(self);
                glib::timeout_add_local_once(delay, move || {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    // Own statement, for the reason above: the pass re-borrows the
                    // coalescer as its last act.
                    let performs = inner.preview_coalescer.borrow_mut().fire(generation);
                    if performs {
                        // A one-shot fires outside every `pane.wake`, so it opens its own `pane.prev` (`frame_stats`'
                        // nesting contract). The guard is named: `let _ =` would drop it at once.
                        let _guard = frame_metrics::scope(Bucket::PanePrev);
                        inner.run_preview_render_pass();
                    }
                });
            }
        }
    }

    /// Whether any pane's bound source has moved past what its web view holds.
    ///
    /// One `panes` borrow and a `Cell` comparison per pane: no `String` clone and
    /// neither the `preview` nor the `pending_fragment` borrow the render pass
    /// takes, because this runs on EVERY wake with a preview open.
    fn any_preview_due(&self) -> bool {
        let panes = self.panes.borrow();
        panes.values().any(|p| {
            let Some(current) = p.current_load.get() else {
                return false;
            };
            preview_ui::needs_reload(Some(current), p.loaded.get())
        })
    }

    /// Renders every due pane's document and loads it into that pane's web view.
    ///
    /// **The only function in this crate that calls `WolfCore::render_preview`, and
    /// the only one that calls [`PreviewCoalescer::rendered`]** — which is its last
    /// statement, so no path through it can forget to record the render.
    ///
    /// The liveness gate is read again here, and that is not a duplicate of
    /// [`Self::request_preview_render`]'s: this call can arrive from a one-shot armed
    /// milliseconds ago, into a Neovim that wedged in between. A refusal returns
    /// WITHOUT recording a render — as does the core being taken out mid-loop — so
    /// the burst stays pending and the next due wake re-arms it, at a zero delay
    /// once the staleness budget is spent.
    ///
    /// A pass that passes the gate records a render whether or not any pane turned
    /// out to be due: the due set is re-derived here rather than captured at arm
    /// time, and "nothing is due" is exactly "there is nothing pending".
    fn run_preview_render_pass(&self) {
        // Re-derived, never captured at arm time: a pane can close between the arm
        // and the fire, and `detect_closes` will have removed its entry by now.
        let ids: Vec<PaneId> = self.panes.borrow().keys().copied().collect();

        let liveness = {
            let core_ref = self.core.borrow();
            core_ref.as_ref().map(WolfCore::liveness)
        };
        if !preview_ui::may_render(liveness) {
            return;
        }

        // Every field is read in this one borrow, at one instant: `update` depends on `loaded` and a
        // pending fragment, and the blocking `render_preview` sits between here and the load.
        let due: Vec<DueRender> = {
            let panes = self.panes.borrow();
            ids.iter()
                .filter_map(|id| {
                    let p = panes.get(id)?;
                    let current = p.current_load.get()?;
                    let loaded = p.loaded.get();
                    if !preview_ui::needs_reload(Some(current), loaded) {
                        return None;
                    }
                    // Each `RefCell` read is its own statement, so no borrow outlives
                    // the value it produces.
                    let source_path = p
                        .preview
                        .borrow()
                        .as_ref()
                        .map(|info| info.source_path.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let fragment_pending = p.pending_fragment.borrow().is_some();
                    Some(DueRender {
                        id: *id,
                        load: current,
                        source_path,
                        update: preview_ui::document_update(current, loaded, fragment_pending),
                    })
                })
                .collect()
        };
        for DueRender {
            id,
            load,
            source_path,
            update,
        } in due
        {
            let html = {
                let core_ref = self.core.borrow();
                let Some(core) = core_ref.as_ref() else {
                    return;
                };
                // The blocking RPC alone, with neither borrow nor load inside it.
                let render_start = frame_metrics::begin();
                let html = core.render_preview(load.source_bufnr);
                frame_metrics::end(Bucket::PrevRender, render_start);
                html
            };
            let load_start = frame_metrics::begin();
            self.load_preview_document(id, &html, &source_path, update);
            frame_metrics::end(Bucket::PrevLoad, load_start);
            // Recorded whatever the HTML, empty included; sound only because every due pane has a view.
            // See notes/crates/wolf-gnome/src/pane_view.rs.md#every-due-pane-has-a-view
            if let Some(p) = self.panes.borrow().get(&id) {
                p.loaded.set(Some(load));
            }
        }
        // The one funnel, and the LAST statement of it.
        self.preview_coalescer.borrow_mut().rendered(Instant::now());
    }

    /// Creates pane `pane_id`'s web view when it becomes a preview, and removes and
    /// drops it when it stops being one. No-op when the two already agree.
    ///
    /// **Lazy, never eager.** A `WebView` spawns its own WebProcess; creating one per
    /// pane at launch would move every existing cage smoke's timing budget for panes
    /// that will never show a preview.
    ///
    /// The view is an OVERLAY child of the pane's `host`, so it composites above the
    /// `DrawingArea` and below the window-level overlay the pickers live in — GTK 4
    /// paints overlay children after the main child and all its descendants, so a
    /// picker is over a preview by construction.
    ///
    /// The signal handlers are connected HERE, on the one path that creates a view, so
    /// a view can never exist without them: `decide-policy` routes a clicked link
    /// through [`Self::on_preview_link`], `load-changed` applies a waiting cross-file
    /// fragment or saved scroll through [`Self::on_preview_load_finished`], and the
    /// view's own `webkit6::UserContentManager` runs [`preview_ui::SCROLL_REPORT_JS`]
    /// and hands each report to [`Self::on_scroll_report`], and a capture-phase primary
    /// `gtk::GestureClick` runs [`Self::on_pane_clicked`] on a press in the page (see the
    /// module's "Mouse and scroll"). Each captures a [`Weak`]
    /// rather than the `Rc`, since the view outlives nothing but is owned by a
    /// `PaneWidgets` this `PaneInner` owns.
    ///
    /// [`Weak`]: std::rc::Weak
    fn sync_preview_view(self: &Rc<Self>, pane_id: PaneId) {
        let panes = self.panes.borrow();
        let Some(p) = panes.get(&pane_id) else {
            return;
        };
        let wants = p.preview.borrow().is_some();
        let has = p.web.borrow().is_some();
        if wants == has {
            return;
        }
        if wants {
            let content = webkit6::UserContentManager::new();
            content.add_script(&webkit6::UserScript::new(
                preview_ui::SCROLL_REPORT_JS,
                webkit6::UserContentInjectedFrames::TopFrame,
                webkit6::UserScriptInjectionTime::Start,
                &[],
                &[],
            ));
            if !content.register_script_message_handler(preview_ui::SCROLL_REPORT_HANDLER, None) {
                eprintln!("wolf-gnome: the preview scroll report handler could not be registered");
            }
            {
                let weak = Rc::downgrade(self);
                content.connect_script_message_received(
                    Some(preview_ui::SCROLL_REPORT_HANDLER),
                    move |_content, value| {
                        if let Some(inner) = weak.upgrade() {
                            inner.on_scroll_report(pane_id, value.to_double());
                        }
                    },
                );
            }
            let view = webkit6::WebView::builder()
                .user_content_manager(&content)
                .build();
            // No focus may enter the view, matching its host: a focusable widget under `pane_area` that a
            // rebuild destroys is the wedge `focus_inside_pane_area` guards against.
            view.set_focusable(false);
            view.set_can_focus(false);
            {
                let weak = Rc::downgrade(self);
                view.connect_decide_policy(move |_view, decision, decision_type| {
                    // `PolicyDecisionType` first, not redundant with the downcast: `NewWindowAction` is the same
                    // class. See notes/wolf-gnome/following-a-link-in-the-preview.md
                    if decision_type != webkit6::PolicyDecisionType::NavigationAction {
                        return false;
                    }
                    let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                    else {
                        return false;
                    };
                    let Some(action) = nav.navigation_action() else {
                        return false;
                    };
                    // `Other` is the initial `load_html`'s type, so filtering on `LinkClicked` lets every non-click
                    // through untouched.
                    if action.navigation_type() != webkit6::NavigationType::LinkClicked {
                        return false;
                    }
                    let uri = action.request().and_then(|r| r.uri());
                    let Some(uri) = uri.filter(|u| !u.is_empty()) else {
                        return false;
                    };
                    // Answer first, act second: `on_preview_link` can issue the blocking `preview_file`, which would
                    // hold WebKit's signal emission open for a timeout budget.
                    decision.ignore();
                    if let Some(inner) = weak.upgrade() {
                        inner.on_preview_link(pane_id, &uri);
                    }
                    // `true` means this handler answered; `false` lets the default `use_()` an answered decision, and
                    // an unconditional `true` leaves the initial load unanswered and the preview blank.
                    true
                });
            }
            {
                let weak = Rc::downgrade(self);
                view.connect_load_changed(move |_view, event| {
                    if event != webkit6::LoadEvent::Finished {
                        return;
                    }
                    if let Some(inner) = weak.upgrade() {
                        inner.on_preview_load_finished(pane_id);
                    }
                });
            }
            {
                // Capture phase, since WebKit's own click gesture claims the press in the bubble phase. Never
                // claim here, or WebKit loses the press and with it the link click and the drag selection.
                let click = gtk::GestureClick::new();
                click.set_button(gdk::BUTTON_PRIMARY);
                click.set_propagation_phase(gtk::PropagationPhase::Capture);
                let weak = Rc::downgrade(self);
                click.connect_pressed(move |_click, _n_press, _x, _y| {
                    if let Some(inner) = weak.upgrade() {
                        inner.on_pane_clicked(pane_id);
                    }
                });
                view.add_controller(click);
            }
            p.host.add_overlay(&view);
            // Explicit, though `false` is GTK's default: a measured WebView would add its size request to the
            // overlay's and inflate the pane minimum (`editor_inset::min_pane_size`, every smoke's geometry).
            p.host.set_measure_overlay(&view, false);
            *p.web.borrow_mut() = Some(view);
        } else {
            // Taken out in its own statement, so no borrow of `web` is live across the
            // GTK teardown below.
            let existing = p.web.borrow_mut().take();
            if let Some(view) = existing {
                p.host.remove_overlay(&view);
                // These belong to the view: a fresh view has an empty document, so a stale `head_len` would
                // body-swap into a missing `<head>` and a stale fragment or scroll apply to another page.
                p.loaded.set(None);
                p.head_len.set(0);
                p.root_style.borrow_mut().clear();
                *p.pending_fragment.borrow_mut() = None;
                p.reported_scroll.set(None);
                p.pending_scroll.set(None);
            }
        }
    }

    /// Carries out what a click on a link inside pane `pane_id`'s preview means,
    /// having already answered WebKit's navigation decision.
    ///
    /// `uri` is what WebKit resolved against the document's base URI, so the
    /// relative-to-absolute arithmetic is already done and
    /// [`preview_link::classify`] only has to name the shape. The match carries no
    /// `_` arm, so a new [`PreviewLink`] variant is an `E0004` here.
    ///
    /// The pane's window handle and its bound source path are looked up PER EVENT
    /// rather than captured in the signal closure ([`Self::on_pane_press`]'s pattern):
    /// both move when the pane is rebound, and following the previous binding would
    /// repoint a pane the user is no longer looking at.
    ///
    /// A `file:` link core declines is PRINTED and never handed to the desktop's
    /// default handler; [`crate::preview_link`] states why.
    fn on_preview_link(self: &Rc<Self>, pane_id: PaneId, uri: &str) {
        let win = self.panes.borrow().get(&pane_id).map(|p| p.win);
        let Some(win) = win else {
            return;
        };
        let source_path = self
            .panes
            .borrow()
            .get(&pane_id)
            .map(|p| {
                p.preview
                    .borrow()
                    .as_ref()
                    .map(|info| info.source_path.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .unwrap_or_default();

        match preview_link::classify(uri, &source_path) {
            PreviewLink::OpenExternally { uri } => {
                let parent = self.toplevel_window();
                launch_uri(parent.as_ref(), &uri, "preview link");
            }
            PreviewLink::ScrollToFragment { fragment } => {
                self.scroll_preview_to_fragment(pane_id, &fragment);
            }
            PreviewLink::PreviewFile { path, fragment } => {
                // `preview_file` blocks the main thread, so it takes the same liveness gate as every other call.
                // See notes/wolf-gnome/crash-and-stall-recovery.md
                let liveness = {
                    let core_ref = self.core.borrow();
                    core_ref.as_ref().map(WolfCore::liveness)
                };
                match preview_ui::preview_file_press(liveness) {
                    PreviewFilePress::Refuse(reason) => {
                        eprintln!("wolf-gnome: preview link not followed: {reason}");
                    }
                    PreviewFilePress::Follow => {
                        let source_bufnr = {
                            let core_ref = self.core.borrow();
                            core_ref
                                .as_ref()
                                .map_or(0, |core| core.preview_file(win, &path))
                        };
                        if source_bufnr > 0 {
                            // Unconditionally, `Some` or `None`: writing only `Some` lets a later fragment-less link scroll
                            // to the previous link's anchor.
                            if let Some(p) = self.panes.borrow().get(&pane_id) {
                                *p.pending_fragment.borrow_mut() = fragment;
                            }
                        } else {
                            eprintln!(
                                "wolf-gnome: preview link not followed: the captive Neovim \
                                 declined to preview {path:?} — it is unreadable, it is not \
                                 Markdown, or the RPC failed"
                            );
                        }
                    }
                }
            }
            PreviewLink::Refuse(reason) => {
                eprintln!("wolf-gnome: preview link not followed: {reason}");
            }
        }
    }

    /// Sends the pane's root style again, then applies a waiting cross-file fragment,
    /// else a restored pane's saved scroll, once pane `pane_id`'s new document has
    /// finished loading.
    ///
    /// The style goes first, because one changed while the load was in flight is not in
    /// the loaded document's `<html>` tag, and a scroll must land on the capped layout.
    ///
    /// Connected to `load-changed` and reached on [`webkit6::LoadEvent::Finished`]
    /// alone. That edge is produced by a real `load_html` and NEVER by an in-place
    /// body swap, which is why [`preview_ui::document_update`] forces a full load
    /// whenever the fragment slot is occupied. A restored preview's first load is a
    /// full one, since nothing was loaded before it.
    ///
    /// Each slot is TAKEN in a statement of its own, so the scroll runs once and a
    /// later unrelated load — the next edit's re-render — does not repeat it.
    fn on_preview_load_finished(&self, pane_id: PaneId) {
        let restyle = self.panes.borrow().get(&pane_id).and_then(|p| {
            let style = p.root_style.borrow();
            if style.is_empty() {
                return None;
            }
            Some((
                p.web.borrow().clone()?,
                preview_width::apply_root_style_js(&style),
            ))
        });
        if let Some((view, script)) = restyle {
            view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
                if let Err(err) = result {
                    eprintln!("wolf-gnome: preview root style failed: {err}");
                }
            });
        }
        let fragment = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| p.pending_fragment.borrow_mut().take());
        if let Some(fragment) = fragment {
            self.scroll_preview_to_fragment(pane_id, &fragment);
            return;
        }
        let pending = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| Some((p.pending_scroll.take()?, p.web.borrow().clone()?)));
        let Some((fraction, view)) = pending else {
            return;
        };
        let script = preview_ui::scroll_to_fraction_js(fraction);
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
            if let Err(err) = result {
                eprintln!("wolf-gnome: preview scroll restore failed: {err}");
            }
        });
    }

    /// Records a scroll fraction pane `pane_id`'s page reported, when
    /// [`preview_ui::reported_scroll`] accepts it.
    fn on_scroll_report(&self, pane_id: PaneId, value: f64) {
        let Some(scroll) = preview_ui::reported_scroll(value) else {
            return;
        };
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.reported_scroll.set(Some(scroll));
        }
    }

    /// Scrolls pane `pane_id`'s preview to the element with id `fragment`.
    ///
    /// Shared by the same-document arm of [`Self::on_preview_link`] and by
    /// [`Self::on_preview_load_finished`], because the two differ only in WHEN they
    /// run. An encoding failure prints and issues nothing rather than falling back to
    /// a raw interpolation, which would be a script-injection seam
    /// ([`preview_link::scroll_into_view_js`]).
    fn scroll_preview_to_fragment(&self, pane_id: PaneId, fragment: &str) {
        let view = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| p.web.borrow().clone());
        let Some(view) = view else {
            return;
        };
        match preview_link::scroll_into_view_js(fragment) {
            Ok(script) => {
                view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
                    if let Err(err) = result {
                        eprintln!("wolf-gnome: preview fragment scroll failed: {err}");
                    }
                })
            }
            Err(err) => eprintln!(
                "wolf-gnome: preview fragment {fragment:?} could not be encoded ({err}); \
                 no scroll issued"
            ),
        }
    }

    /// The toplevel [`gtk::Window`] this pane view is inside, or `None` before it is
    /// rooted.
    ///
    /// Only [`launch_uri`] needs it, as the parent the desktop portal centres its
    /// chooser on, and `None` is legal there — it costs the dialog its parent and
    /// nothing else.
    fn toplevel_window(&self) -> Option<gtk::Window> {
        self.pane_area.root().and_downcast::<gtk::Window>()
    }

    /// Frames pane `pane_id`'s web view to the whole pane below its statusbar strip, by
    /// margins on the overlay child, and sends its page the root style that caps the
    /// content when that style changed.
    ///
    /// The view spans the gutters and side margins so the page's scrollbar sits at the
    /// pane's edge and the margins scroll and click as the page. The cap is the page's,
    /// [`preview_width::root_style`] under the same [`Self::pane_cap`] an editor grid
    /// uses, so the content lands on [`Self::pane_grid_rect_for`]'s rect. That cap comes
    /// from the pane's own cached `full_width`, which for a preview pane is
    /// [`PreviewInfo::source_full_width`]: the SOURCE buffer's flag, never the preview
    /// window's, whose entry describes a scratch buffer nobody reads.
    fn apply_preview_frame(&self, pane_id: PaneId) {
        let panes = self.panes.borrow();
        let Some(p) = panes.get(&pane_id) else {
            return;
        };
        let view = p.web.borrow().clone();
        let Some(view) = view else {
            return;
        };
        view.set_margin_start(0);
        view.set_margin_top(px(self.statusbar.height));
        view.set_margin_end(0);
        view.set_margin_bottom(0);
        let style = preview_width::root_style(self.pane_cap(p.full_width.get()), EDITOR_PADDING_PX);
        if *p.root_style.borrow() == style {
            return;
        }
        let script = preview_width::apply_root_style_js(&style);
        *p.root_style.borrow_mut() = style;
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
            if let Err(err) = result {
                eprintln!("wolf-gnome: preview root style failed: {err}");
            }
        });
    }

    /// Puts `html` on screen in pane `pane_id`'s web view: IN PLACE by swapping the
    /// body where that is sound, and by a full `load_html` where it is not.
    ///
    /// A full load carries the pane's root style in its `<html>` tag
    /// ([`preview_width::styled_document`]), so it never paints uncapped, while the head
    /// offset and the body are read from the raw `html`, so offsets compare raw to raw.
    ///
    /// ## The scroll measurement — do NOT simplify this back to `load_html`
    ///
    /// A full `load_html` DESTROYS the scroll offset. Measured under `cage` on a
    /// 1,114,719-byte document from the real renderer: `window.scrollY` read **0 in 24
    /// of 24** samples having been 2000 immediately before, while the JSON body swap
    /// preserved it in 24 of 24 — at 5.3 ms against 55.7 ms, shipping ~102 KB per
    /// keystroke instead of 1.11 MB, and re-decoding no inlined base64 font at all.
    /// The symptom of "simplifying" this is the reader thrown back to the top of the
    /// document on every keystroke, which is exactly what a live preview is not.
    ///
    /// ## The two guards, and why the head alone is not enough
    ///
    /// `crates/wolf-core/src/nvim.rs` documents the rendered `<head>` as
    /// BYTE-IDENTICAL on every call — theme and width mode are fixed, so only the body
    /// changes. A body swap
    /// leaves the committed `<head>` in place, so a head that MOVED would mean stale
    /// CSS. A first load into a view, an absent `</head>`, an offset differing from
    /// the recorded one, a body that cannot be carved out, or a JSON encoding that
    /// fails all fall back to `load_html` and re-record the offset.
    ///
    /// That byte-identity is also precisely why the head offset cannot see a SOURCE
    /// SWITCH: two different files render to the same head at the same offset. So the
    /// caller's [`preview_ui::document_update`] is a SEPARATE conjunct ahead of it,
    /// and it is what forces a full load when the pane's source buffer changed or a
    /// cross-file fragment is waiting. Without it, following a link would swap the
    /// linked file's body into a document whose base URI still names the previous
    /// file's directory, and the waiting fragment would have no `LoadEvent::Finished`
    /// edge to fire on.
    ///
    /// ## The base URI
    ///
    /// A full load hands `load_html` [`preview_link::file_uri_for`]`(source_path)`,
    /// which names the SOURCE FILE rather than its directory — so a relative
    /// `beta.md` in the document resolves by replacing the last segment. `None` for a
    /// nameless buffer, which is passed straight through, and what a click in THAT
    /// document delivers is half documented and half measured.
    /// `webkit_web_view_load_html` says a `NULL` base "defaults to `about:blank`", so
    /// a fragment-only href is EXPECTED to arrive as `about:blank#frag` — unmeasured
    /// here, and the reason [`preview_link::classify`]'s first two rows exist. A
    /// RELATIVE href was MEASURED to arrive RAW (`uri="lnkinto.md"`), which is that
    /// table's row 9 rather than anything `about:`. Neither shape is reachable from
    /// the running application, because [`preview_link::file_uri_for`] answers `Some`
    /// for every real source path; its own docs carry the two inputs that answer
    /// `None` and why neither occurs. One observable consequence of having a file
    /// origin at all is that a relative `![](img.png)` can resolve from disk;
    /// everything else the renderer emits is inlined.
    ///
    /// ## The documented "an absolute path kills the web process" hazard does NOT fire
    ///
    /// `webkit_web_view_load_html`'s own documentation — still shipped in the pinned
    /// WebKitGTK's `WebKit-6.0.gir` — says that when `base_uri` is non-null, "absolute
    /// local paths that are not children of @base_uri will cause the web process to
    /// terminate". Core passes `Tag::Image` and raw HTML blocks through verbatim, so an
    /// ordinary user document arrives here carrying whatever absolute path its author
    /// wrote. Were that sentence true on this front-end, a base URI would be WORSE than
    /// none: merely previewing a file would kill the pane.
    ///
    /// MEASURED under `cage`, one run per document, each read from a temporarily
    /// connected `web-process-terminated` handler: an `<img>` naming a real file by
    /// absolute path OUTSIDE the base's directory (it rendered), an absolute path that
    /// does not exist, `<img src="/etc/hosts">`, `/etc/passwd`, `file:///etc/shadow`,
    /// a `../` traversal, an out-of-base `<link rel=stylesheet>` and `<script src>`
    /// (both applied), an out-of-base `<iframe>`, and the relative and in-base
    /// controls.
    ///
    /// **The signal fired in none of the eleven.** Every run reached
    /// `LoadEvent::Finished` with the preview still bound and the app alive. The
    /// handler's own falsifier was run rather than assumed: `SIGKILL` to the
    /// WebProcess produced `reason=Crashed` on the same build, so the silence is
    /// evidence and not an unwired signal.
    ///
    /// Pixels are NOT a reading of this and a re-measurement must not use them: after
    /// that deliberate kill the capture was byte-identical to the healthy one, because
    /// the last committed frame stays on screen. Connect the signal.
    ///
    /// No smoke repeats this measurement, so a WebKitGTK bump owes it again by the
    /// same method: a connected `web-process-terminated` handler over the same
    /// documents.
    ///
    /// ## The one behavioural asymmetry between the two paths
    ///
    /// A `<script>` element created by `DOMParser` is flagged "already started" and
    /// does NOT run when it is adopted into the live document, whereas `load_html`
    /// runs it. pulldown-cmark passes raw HTML straight through, so a Markdown source
    /// containing a literal `<script>` behaves differently on the two paths. The
    /// in-place behaviour is the safer of the two, and making them uniform is not
    /// worth trading the measurement above for.
    fn load_preview_document(
        &self,
        pane_id: PaneId,
        html: &str,
        source_path: &str,
        update: DocumentUpdate,
    ) {
        let Some((view, recorded, root_style)) = ({
            let panes = self.panes.borrow();
            panes.get(&pane_id).and_then(|p| {
                let view = p.web.borrow().clone()?;
                Some((view, p.head_len.get(), p.root_style.borrow().clone()))
            })
        }) else {
            return;
        };

        let head = head_offset(html);
        // The whole in-place branch or nothing: strategy allows it, head present and unmoved, and a
        // body carveable from the document.
        let swap = match (head, body_inner(html)) {
            (Some(offset), Some(body))
                if update == DocumentUpdate::InPlaceEligible
                    && recorded != 0
                    && offset == recorded =>
            {
                Some(body)
            }
            _ => None,
        };

        if let Some(body) = swap {
            match preview_swap_payload(body) {
                Ok(literal) => {
                    let script = preview_swap_script(&literal);
                    view.evaluate_javascript(
                        &script,
                        None,
                        None,
                        gio::Cancellable::NONE,
                        // A failed swap leaves the previous document and prints; no re-arm, as the next edit reloads.
                        |result| {
                            if let Err(err) = result {
                                eprintln!("wolf-gnome: preview body swap failed: {err}");
                            }
                        },
                    );
                    return;
                }
                Err(err) => {
                    eprintln!(
                        "wolf-gnome: preview body could not be encoded ({err}); \
                         falling back to a full load"
                    );
                }
            }
        }

        view.load_html(
            &preview_width::styled_document(html, &root_style),
            preview_link::file_uri_for(source_path).as_deref(),
        );
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.head_len.set(head.unwrap_or(0));
        }
    }

    /// Builds a pane's `DrawingArea`, wiring its draw func (paint its grid + cursor),
    /// resize (per-grid + global resize), and the three pointer controllers.
    ///
    /// The area is deliberately NOT `focusable`: it is destroyed whenever its Neovim
    /// window closes, and a destroyed focus widget leaves the toplevel with none —
    /// see this module's "Focus" section and `crates/wolf-gnome/src/README.md`.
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
    /// click. See `crates/wolf-gnome/src/README.md`.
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

    /// The pane's bound grid plus that grid's LIVE dimensions from the snapshot.
    ///
    /// `None` when the pane is unbound, or its grid is not (yet) in the snapshot —
    /// in which case no mouse or scroll event is sent at all, because there is no
    /// grid to name and no dimensions to clamp against.
    ///
    /// The snapshot guard is dropped before this returns; nothing here calls into
    /// [`WolfCore`] while holding it.
    fn grid_and_dims(&self, pane_id: PaneId) -> Option<GridTarget> {
        let (grid, rect) = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            (
                p.grid.get()?,
                self.pane_grid_rect(&p.area, self.pane_cap(p.full_width.get())),
            )
        };
        self.dims_for_grid(grid, rect)
    }

    /// The LIVE dimensions of `grid`, paired with the pane rectangle `rect` the
    /// event's coordinates are relative to, as a [`GridTarget`].
    ///
    /// Used by the drag/release path, which must NOT re-resolve the pane's current
    /// grid: the drag targets the grid PINNED at press, so following a rebind
    /// mid-drag would silently retarget the selection. `rect` is the caller's
    /// because it belongs to the pane the gesture started in, whatever grid is
    /// pinned.
    ///
    /// `usize -> u16` goes through `try_from`, never `as`: a grid wider than
    /// `u16::MAX` is impossible in practice, but saturating is the only honest
    /// answer if it ever happened, and a wrapping cast would produce a cell inside
    /// a grid that does not exist.
    fn dims_for_grid(&self, grid: u64, rect: GridRect) -> Option<GridTarget> {
        let core_ref = self.core.borrow();
        let core = core_ref.as_ref()?;
        let snap = core.read_snapshot();
        let g = snap.grid(grid)?;
        Some(GridTarget {
            grid,
            cols: u16::try_from(g.cols).unwrap_or(u16::MAX),
            rows: u16::try_from(g.rows).unwrap_or(u16::MAX),
            grid_rect: rect,
        })
    }

    /// Press: FOCUS FIRST, then the mouse event, then pin the drag grid + button.
    ///
    /// The ordering is guaranteed rather than hoped for: `focus_win` and `send_mouse`
    /// are enqueued on the SAME ordered input channel, so nvim sees the focus change
    /// before the press.
    ///
    /// The gesture takes every button, for terminal panes ([`Self::on_terminal_press`]); an
    /// editor pane returns at once on any button but the primary, before focusing anything
    /// and without pinning, so it stays primary-only.
    fn on_pane_press(self: &Rc<Self>, pane_id: PaneId, x: f64, y: f64, g: &gtk::GestureDrag) {
        // The press is the ONE callback that reads the live button; every later
        // one reuses this number (see `send_pane_mouse`).
        let button = g.current_button();
        if let Some(session) = self.pane_terminal(pane_id) {
            self.on_terminal_press(pane_id, session, button, (x, y), g);
            return;
        }
        if button != gdk::BUTTON_PRIMARY {
            return;
        }
        // Reusing the existing handler verbatim is what preserves focus-on-click.
        self.on_pane_clicked(pane_id);
        let Some(target) = self.grid_and_dims(pane_id) else {
            return;
        };
        self.send_pane_mouse(target, MouseAction::Press, button, x, y, g);
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.drag_grid.set(Some(target.grid));
            p.drag_button.set(Some(button));
        }
    }

    /// Drag: forwarded UNCONDITIONALLY on every callback — no throttling and no
    /// "only when the cell changed" dedupe.
    fn on_pane_drag(&self, pane_id: PaneId, off_x: f64, off_y: f64, g: &gtk::GestureDrag) {
        if let Some((session, button, x, y)) = self.terminal_drag_point(pane_id, off_x, off_y, g) {
            let button = terminal_input::mouse_button(button);
            let state = g.current_event_state();
            let kind = TerminalMouseKind::Motion;
            self.send_terminal_mouse(pane_id, session, kind, button, (x, y), state);
            return;
        }
        let Some((target, button, x, y)) = self.drag_point(pane_id, off_x, off_y, g) else {
            return;
        };
        self.send_pane_mouse(target, MouseAction::Drag, button, x, y, g);
    }

    /// Release at the current point, then unpin the drag grid and button.
    fn on_pane_release(&self, pane_id: PaneId, off_x: f64, off_y: f64, g: &gtk::GestureDrag) {
        if let Some((session, button, x, y)) = self.terminal_drag_point(pane_id, off_x, off_y, g) {
            let button = terminal_input::mouse_button(button);
            let state = g.current_event_state();
            let kind = TerminalMouseKind::Release;
            self.send_terminal_mouse(pane_id, session, kind, button, (x, y), state);
        } else if let Some((target, button, x, y)) = self.drag_point(pane_id, off_x, off_y, g) {
            self.send_pane_mouse(target, MouseAction::Release, button, x, y, g);
        }
        // Unpin even when the send was skipped, so a failed lookup cannot strand a
        // stale grid (or button) into the NEXT drag.
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.drag_grid.set(None);
            p.drag_button.set(None);
            p.drag_terminal.set(None);
        }
    }

    /// A press on terminal pane `pane_id` showing `session`: the primary button also focuses
    /// the pane, then primary, middle and secondary each send a press and pin the session and
    /// the button for the drag. Core decides between the program's mouse tracking and a selection.
    fn on_terminal_press(
        &self,
        pane_id: PaneId,
        session: TerminalId,
        button: u32,
        at: (f64, f64),
        g: &gtk::GestureDrag,
    ) {
        let Some(mouse_button) = terminal_input::mouse_button(button) else {
            return;
        };
        if button == gdk::BUTTON_PRIMARY {
            self.on_pane_clicked(pane_id);
        }
        let state = g.current_event_state();
        let kind = TerminalMouseKind::Press;
        self.send_terminal_mouse(pane_id, session, kind, Some(mouse_button), at, state);
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.drag_terminal.set(Some(session));
            p.drag_button.set(Some(button));
        }
    }

    /// The absolute pane-local point of a terminal drag update or end, with the session and
    /// the button pinned at press; `None` when no terminal press pinned them.
    fn terminal_drag_point(
        &self,
        pane_id: PaneId,
        off_x: f64,
        off_y: f64,
        g: &gtk::GestureDrag,
    ) -> Option<(TerminalId, u32, f64, f64)> {
        let (session, button) = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            (p.drag_terminal.get()?, p.drag_button.get()?)
        };
        let (start_x, start_y) = g.start_point()?;
        Some((session, button, start_x + off_x, start_y + off_y))
    }

    /// Pane-local point `x`, `y` of `pane_id` as the pixels `session` divides by its cell
    /// size: the size last sent to it, else the measured cell's.
    fn terminal_point(
        &self,
        pane_id: PaneId,
        session: TerminalId,
        x: f64,
        y: f64,
    ) -> Option<(f32, f32)> {
        let rect = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            self.pane_grid_rect(&p.area, self.pane_cap(p.full_width.get()))
        };
        let (cell_w, cell_h) = (self.metrics.cell_w, self.metrics.cell_h);
        let size = self
            .sent_terminal_sizes
            .borrow()
            .get(&session)
            .copied()
            .unwrap_or_else(|| terminal_geometry::size(1, 1, cell_w, cell_h));
        Some(terminal_geometry::pointer_pixels(
            x, y, rect, cell_w, cell_h, size,
        ))
    }

    /// Sends `session` a mouse event of `kind` at pane-local `at`, with the modifiers of
    /// `state`.
    fn send_terminal_mouse(
        &self,
        pane_id: PaneId,
        session: TerminalId,
        kind: TerminalMouseKind,
        button: Option<MouseButton>,
        at: (f64, f64),
        state: gdk::ModifierType,
    ) {
        let Some((x, y)) = self.terminal_point(pane_id, session, at.0, at.1) else {
            return;
        };
        let mods = terminal_input::pointer_mods(state);
        if let Some(core) = self.core.borrow().as_ref() {
            core.terminal_mouse(
                session,
                TerminalMouseEvent {
                    kind,
                    button,
                    x,
                    y,
                    shift: mods.shift,
                    ctrl: mods.ctrl,
                    alt: mods.alt,
                },
            );
        }
    }

    /// Reconstructs the absolute widget-local point of a drag update/end and pairs
    /// it with the grid AND button PINNED at press.
    ///
    /// `GestureDrag`'s update/end callbacks carry OFFSETS FROM THE START POINT, not
    /// absolute coordinates, so the point is `start_point() + offset`. That
    /// reconstructed point routinely lands OUTSIDE the widget — negative, or past
    /// the right/bottom edge — and nothing here rejects it: [`cell_at`] clamps it to
    /// the nearest edge cell, which is exactly what makes drag-past-the-edge
    /// selection extend to the last row/column instead of stalling.
    ///
    /// Returns `None` when the gesture is no longer active (no start point) or the
    /// sequence never pinned a grid/button.
    fn drag_point(
        &self,
        pane_id: PaneId,
        off_x: f64,
        off_y: f64,
        g: &gtk::GestureDrag,
    ) -> Option<(GridTarget, u32, f64, f64)> {
        let (start_x, start_y) = g.start_point()?;
        let (grid, button, rect) = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            (
                p.drag_grid.get()?,
                p.drag_button.get()?,
                // Gesture coordinates are local to `pane_id`'s own area whatever grid is pinned, so the rect
                // and its cap are this pane's.
                self.pane_grid_rect(&p.area, self.pane_cap(p.full_width.get())),
            )
        };
        // The PINNED grid's dims, re-read live — NOT `grid_and_dims(pane_id)`, which
        // would follow a rebind and retarget the drag mid-sequence.
        let target = self.dims_for_grid(grid, rect)?;
        Some((target, button, start_x + off_x, start_y + off_y))
    }

    /// Encodes button + modifiers via the pure [`mouse::mouse_input`] seam, maps the
    /// widget-local point to a grid cell via [`cell_at`], and sends the event.
    ///
    /// A button the seam refuses (anything but the primary) sends nothing at all.
    ///
    /// **The BUTTON is pinned at press; the MODIFIERS are not, and that asymmetry is
    /// deliberate.** `button` is the number [`Self::on_pane_press`] captured and
    /// stashed in `drag_button`, replayed for every drag/release callback of the
    /// sequence rather than re-read from the gesture. The GTK 4.22.4 source says
    /// `current_button()` is still valid inside `drag-end` (the button is cleared only
    /// AFTER the signal emission), but nothing in this repo's harness can execute that
    /// path (`crates/wolf-gnome/tests/README.md`, "Deliberate test gaps"), and if it
    /// ever reported `0` the seam would refuse it, the `Release` would be dropped
    /// silently, and nvim would be stranded mid-drag in visual mode. Pinning costs one
    /// `Cell` and removes that failure mode entirely. The MODIFIERS, by contrast, are
    /// re-read LIVE on every callback, so a modifier pressed or released mid-drag takes
    /// effect at once. Both still go through the one pure seam, which is why the pinned
    /// value is the raw GDK NUMBER rather than an already-translated
    /// `wolf_core::MouseButton`: the seam stays the single place that decides which
    /// buttons are forwarded and how the modifier bits map.
    fn send_pane_mouse(
        &self,
        target: GridTarget,
        action: MouseAction,
        button: u32,
        x: f64,
        y: f64,
        g: &gtk::GestureDrag,
    ) {
        let Some(input) = mouse::mouse_input(button, g.current_event_state()) else {
            return;
        };
        // GTK gives pane-local coordinates, `cell_at` wants grid-local; a press in the strip or a gutter
        // goes negative and clamps to the nearest edge cell.
        let (gx, gy) = editor_inset::grid_local(x, y, target.grid_rect);
        let (row, col) = cell_at(
            gx,
            gy,
            self.metrics.cell_w,
            self.metrics.cell_h,
            target.cols,
            target.rows,
        );
        if let Some(core) = self.core.borrow().as_ref() {
            core.send_mouse(MouseEvent {
                button: input.button,
                action,
                grid: target.grid,
                row,
                col,
                ctrl: input.ctrl,
                shift: input.shift,
                alt: input.alt,
            });
        }
    }

    /// Scroll: pick the threshold from the reported unit, hand the delta to this
    /// pane's [`PaneScroll`], and emit that many discrete `ScrollEvent`s.
    ///
    /// The reset-the-carry-on-a-grid-change rule is NOT here: it lives inside
    /// [`PaneScroll::steps_for`], where it is decidable from its arguments and
    /// unit-tested headlessly. That move was made when pointer input had no
    /// end-to-end coverage on Linux at all, so a rule left in this file was a rule
    /// nothing verified. This method IS covered end to end now —
    /// `smoke_headless/pointer.rs`'s `wheel_scroll_moves_the_viewport_under_cage` drives it
    /// from a real `wl_pointer.axis` frame and pins one detent to exactly one line
    /// — but the rule stays in `PaneScroll`: discriminating a per-grid carry would
    /// need two panes and a pointer that scrolls across both, which no smoke does,
    /// and a rule decidable from its arguments is far better pinned headlessly.
    ///
    /// **This method NEVER changes focus** — no `focus_win`, no `set_active_pane`,
    /// no `grab_focus`. Scrolling a background pane must leave the keyboard exactly
    /// where it was.
    fn on_pane_scroll(
        &self,
        pane_id: PaneId,
        dy: f64,
        unit: gdk::ScrollUnit,
        state: gdk::ModifierType,
    ) {
        if let Some(session) = self.pane_terminal(pane_id) {
            self.on_terminal_scroll(pane_id, session, dy, unit, state);
            return;
        }
        let Some(target) = self.grid_and_dims(pane_id) else {
            return;
        };
        let threshold = mouse::scroll_threshold(unit, self.metrics.cell_h);

        // One scoped borrow, dropped before the core: `PaneScroll` is `Copy`, so get/modify/set.
        let Some((steps, pointer)) = ({
            let panes = self.panes.borrow();
            panes.get(&pane_id).map(|p| {
                let mut scroll = p.scroll.get();
                let steps = scroll.steps_for(target.grid, dy, threshold);
                p.scroll.set(scroll);
                (steps, p.pointer.get())
            })
        }) else {
            return;
        };

        let Some((direction, count)) = mouse::scroll_steps(steps) else {
            return;
        };
        // `scroll` carries no coordinates, so the cell comes from the motion controller's recorded
        // position, translated to grid-local as the mouse path's is.
        let (px, py) = pointer;
        let (gx, gy) = editor_inset::grid_local(px, py, target.grid_rect);
        let (row, col) = cell_at(
            gx,
            gy,
            self.metrics.cell_w,
            self.metrics.cell_h,
            target.cols,
            target.rows,
        );
        if let Some(core) = self.core.borrow().as_ref() {
            for _ in 0..count {
                core.send_scroll(ScrollEvent {
                    direction,
                    grid: target.grid,
                    row,
                    col,
                });
            }
        }
    }

    /// A wheel over terminal pane `pane_id`: the steps [`Self::on_pane_scroll`]'s accumulator
    /// yields, as ONE `terminal_scroll` carrying the count, at the recorded pointer. Like the
    /// editor's scroll, it never changes focus.
    fn on_terminal_scroll(
        &self,
        pane_id: PaneId,
        session: TerminalId,
        dy: f64,
        unit: gdk::ScrollUnit,
        state: gdk::ModifierType,
    ) {
        let threshold = mouse::scroll_threshold(unit, self.metrics.cell_h);
        let Some((steps, pointer)) = ({
            let panes = self.panes.borrow();
            panes.get(&pane_id).map(|p| {
                let mut scroll = p.scroll.get();
                // The carry's identity token: the placeholder's grid, as for an editor pane.
                let token = p.grid.get().unwrap_or(session.0);
                let steps = scroll.steps_for(token, dy, threshold);
                p.scroll.set(scroll);
                (steps, p.pointer.get())
            })
        }) else {
            return;
        };
        let Some((direction, count)) = mouse::scroll_steps(steps) else {
            return;
        };
        let Some((x, y)) = self.terminal_point(pane_id, session, pointer.0, pointer.1) else {
            return;
        };
        let mods = terminal_input::pointer_mods(state);
        if let Some(core) = self.core.borrow().as_ref() {
            core.terminal_scroll(
                session,
                TerminalScrollEvent {
                    direction,
                    lines: u16::try_from(count).unwrap_or(u16::MAX),
                    x,
                    y,
                    shift: mods.shift,
                    ctrl: mods.ctrl,
                    alt: mods.alt,
                },
            );
        }
    }

    /// Records the last widget-local pointer position for the scroll handler, and over a
    /// terminal pane whose program tracks the mouse, with no drag pinned, sends the motion.
    fn record_pointer(&self, pane_id: PaneId, x: f64, y: f64, state: gdk::ModifierType) {
        let session = {
            let panes = self.panes.borrow();
            let Some(p) = panes.get(&pane_id) else {
                return;
            };
            p.pointer.set((x, y));
            if p.drag_terminal.get().is_some() {
                return;
            }
            p.terminal.get()
        };
        let Some(session) = session else {
            return;
        };
        let tracking = self
            .core
            .borrow()
            .as_ref()
            .and_then(|core| core.terminal_frame(session))
            .is_some_and(|frame| frame.mouse_tracking);
        if tracking {
            let kind = TerminalMouseKind::Motion;
            self.send_terminal_mouse(pane_id, session, kind, None, (x, y), state);
        }
    }

    /// Paints the native command-line strip.
    ///
    /// Under `ext_messages` (which implicitly enables `ext_cmdline` and sets
    /// `cmdheight=0`) the outer grid 1 empties, so this paints from the folded
    /// [`Snapshot::cmdline`] rather than grid 1's last row: the dialog `prompt`,
    /// then `firstc`, then the flattened cmdline text, with a caret at the byte
    /// position `pos`.
    ///
    /// **The `prompt` is drawn, and that is what makes a `confirm()` dialog
    /// answerable.** A confirm's question is a `confirm`-kind message and its options
    /// line arrives as the cmdline's `prompt`; dropping the prompt leaves the user
    /// pressing keys at a strip that shows nothing.
    ///
    /// Messages are NOT drawn here. They are their own surface ([`draw_toast`]), so a
    /// prompt's question and its options line are on screen at the same time rather
    /// than taking turns in one row.
    ///
    /// [`draw_toast`]: PaneInner::draw_toast
    fn draw_cmdline(&self, cr: &cairo::Context, width: f64) {
        // A SIBLING of `draw.pane` in the draw family, never a child of it: the
        // strip is its own widget with its own draw func.
        let _guard = frame_metrics::scope(Bucket::DrawCmdline);
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        let snap = core.read_snapshot();
        let metrics = &self.metrics;

        // Default colors for the strip (grid 1 is empty under `cmdheight=0`).
        let style = snap.highlights.resolve(0);
        let fg = style.fg.unwrap_or(FALLBACK_FG);
        let bg = style.bg.unwrap_or(FALLBACK_BG);

        // Background band so the emptied grid 1 never shows blank/stale.
        cr.set_source_rgb(
            f64::from(bg.r) / RGB_MAX,
            f64::from(bg.g) / RGB_MAX,
            f64::from(bg.b) / RGB_MAX,
        );
        cr.rectangle(0.0, 0.0, width, metrics.cell_h);
        cr.fill().expect("cairo cmdline background fill failed");

        if !snap.cmdline.active {
            return;
        }
        let prefix = format!("{}{}", snap.cmdline.prompt, snap.cmdline.firstc);
        let text = snap.cmdline.text();
        let line = format!("{prefix}{text}");
        if !line.is_empty() {
            draw_glyph(cr, metrics, 0.0, 0.0, &line, fg, &style);
        }
        let caret_cols = cmdline_ui::cmdline_columns(&prefix, &text, snap.cmdline.pos);
        let caret_x = caret_cols as f64 * metrics.cell_w;
        cr.set_source_rgb(
            f64::from(fg.r) / RGB_MAX,
            f64::from(fg.g) / RGB_MAX,
            f64::from(fg.b) / RGB_MAX,
        );
        cr.rectangle(caret_x, 0.0, CMDLINE_CARET_WIDTH, metrics.cell_h);
        cr.fill().expect("cairo cmdline caret fill failed");
    }

    /// The line count, budget and view the toast surface would draw this frame.
    ///
    /// One function so [`refresh_message_surfaces`] and [`draw_toast`] cannot
    /// disagree about which lines are on screen: the first sizes the widget and the
    /// second fills it, and a second copy of the arithmetic is how a surface ends up
    /// one line taller than its content.
    ///
    /// [`refresh_message_surfaces`]: PaneInner::refresh_message_surfaces
    /// [`draw_toast`]: PaneInner::draw_toast
    fn toast_layout(&self, snap: &Snapshot) -> (Vec<Vec<ToastChunk>>, ToastView) {
        let lines = snap.toast.lines();
        let available = f64::from(self.pane_area.height().max(0));
        let budget = cmdline_ui::toast_budget_rows(available, self.metrics.cell_h);
        let view = cmdline_ui::toast_view(lines.len(), budget, self.toast_scroll.get());
        (lines, view)
    }

    /// Re-measures the toast against the CURRENT scroll offset and re-places the
    /// surface, without touching the per-wake bookkeeping in
    /// [`refresh_message_surfaces`].
    ///
    /// Two callers with two reasons: a render wake, where the message itself may have
    /// changed; and a scroll gesture, which changes only which lines are visible — and
    /// [`place_toast`] sizes the box from the widest VISIBLE line, so the size is a
    /// function of the offset either way.
    ///
    /// [`refresh_message_surfaces`]: PaneInner::refresh_message_surfaces
    /// [`place_toast`]: PaneInner::place_toast
    fn reflow_toast(&self, snap: &Snapshot) {
        let (lines, view) = self.toast_layout(snap);
        self.place_toast(snap.toast.visible, &lines, view);
    }

    /// Sizes, positions and shows or hides the two overlay surfaces for this frame.
    ///
    /// Both are sized to their own content rather than filling the overlay, which is
    /// what keeps the toast's pointer target confined to the box it draws — an
    /// overlay child spanning the window would swallow every click meant for the
    /// buffer underneath it.
    fn refresh_message_surfaces(&self) {
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        let snap = core.read_snapshot();

        // A prompt that stops showing drops its scroll: core hides a confirm toast on every hide, so a
        // new message or re-prompt must not open part-scrolled. Nothing here dismisses a prompt itself.
        if cmdline_ui::prompt_answered(self.toast_was_prompt.get(), snap.toast.visible) {
            self.toast_scroll.set(0);
            self.toast_lines.set(0);
        }
        self.toast_was_prompt
            .set(snap.toast.visible && snap.toast.is_prompt());

        let lines = snap.toast.lines();
        let available = f64::from(self.pane_area.height().max(0));
        let budget = cmdline_ui::toast_budget_rows(available, self.metrics.cell_h);
        let scroll = cmdline_ui::carried_scroll(
            self.toast_lines.get(),
            lines.len(),
            budget,
            self.toast_scroll.get(),
        );
        self.toast_scroll.set(scroll);
        self.toast_lines.set(lines.len());

        self.reflow_toast(&snap);
        self.place_pum(&snap);
    }

    /// Sizes and places the toast surface, or hides it.
    fn place_toast(&self, visible: bool, lines: &[Vec<ToastChunk>], view: ToastView) {
        if !cmdline_ui::toast_is_shown(visible, lines.len()) {
            self.toast_area.set_visible(false);
            return;
        }
        let metrics = &self.metrics;
        let cols = cmdline_ui::toast_width_cols(lines, view);
        let container_w = f64::from(self.container.width().max(0));
        let w = (cols as f64).mul_add(metrics.cell_w, 2.0 * cmdline_ui::SURFACE_PADDING_PX);
        let w = if container_w > 0.0 {
            w.min(container_w)
        } else {
            w
        };
        let h = (view.len as f64).mul_add(metrics.cell_h, 2.0 * cmdline_ui::SURFACE_PADDING_PX);
        self.toast_area.set_content_width(px(w));
        self.toast_area.set_content_height(px(h));
        self.toast_area
            .set_margin_bottom(strip_height(metrics.cell_h));
        self.toast_area.set_visible(true);
    }

    /// The selection, the visible slice and the width in cells the completion popup
    /// would draw this frame.
    ///
    /// One function so [`place_pum`] and [`draw_pum`] cannot disagree about which items
    /// are on screen or how wide the surface is: the first sizes the widget and the
    /// second fills it, and a second copy of the arithmetic is how a popup ends up a
    /// column narrower than the label it truncates. The budget is the toast's, capped at
    /// [`cmdline_ui::PUM_MAX_ROWS`], because both surfaces share the space above the
    /// strip.
    ///
    /// [`place_pum`]: PaneInner::place_pum
    /// [`draw_pum`]: PaneInner::draw_pum
    fn pum_layout(&self, snap: &Snapshot) -> (Option<usize>, PumView, usize) {
        let selected = cmdline_ui::pum_selection(snap.pum.items.len(), snap.pum.selected);
        let available = f64::from(self.pane_area.height().max(0));
        let budget = cmdline_ui::toast_budget_rows(available, self.metrics.cell_h)
            .min(cmdline_ui::PUM_MAX_ROWS);
        let view = cmdline_ui::pum_view(snap.pum.items.len(), selected, budget);
        let cols = cmdline_ui::pum_width_cols(&snap.pum.items, view);
        (selected, view, cols)
    }

    /// Sizes and anchors the completion popup, or hides it.
    ///
    /// Two anchors, both reusing arithmetic that already exists.
    /// `Pum::grid == -1` anchors to the command line, whose `col` is a BYTE offset
    /// into the cmdline text — [`cmdline_ui::cmdline_columns`] converts it, the same
    /// call the caret makes. Any other grid anchors to that pane's cell, which is
    /// [`editor_inset::grid_rect`]'s rectangle (the centring offset, in the one place
    /// it lives) offset by the pane's own position inside the container.
    fn place_pum(&self, snap: &Snapshot) {
        if !snap.pum.visible || snap.pum.items.is_empty() {
            self.pum_area.set_visible(false);
            return;
        }
        let metrics = &self.metrics;
        let (_, view, cols) = self.pum_layout(snap);
        let w = (cols as f64).mul_add(metrics.cell_w, 2.0 * cmdline_ui::SURFACE_PADDING_PX);
        let h = (view.len as f64).mul_add(metrics.cell_h, 2.0 * cmdline_ui::SURFACE_PADDING_PX);

        let container_w = f64::from(self.container.width().max(0));
        let anchor = self.pum_anchor(snap, metrics);
        let x = match container_w {
            cw if cw > 0.0 => anchor.0.clamp(0.0, (cw - w).max(0.0)),
            _ => anchor.0.max(0.0),
        };

        self.pum_area.set_content_width(px(w));
        self.pum_area.set_content_height(px(h));
        self.pum_area.set_margin_start(px(x));
        match anchor.1 {
            // Anchored to the command line: the popup sits directly above the strip.
            None => {
                self.pum_area.set_valign(gtk::Align::End);
                self.pum_area.set_margin_top(0);
                self.pum_area
                    .set_margin_bottom(strip_height(metrics.cell_h));
            }
            // Anchored to a grid cell: `row` is the first row BELOW the completed
            // word, so the popup's top edge is that row's top edge.
            Some(y) => {
                self.pum_area.set_valign(gtk::Align::Start);
                self.pum_area.set_margin_bottom(0);
                self.pum_area.set_margin_top(px(y.max(0.0)));
            }
        }
        self.pum_area.set_visible(true);
    }

    /// The popup's container-local `(x, Some(y))`, or `(x, None)` when it is anchored
    /// to the command line and belongs directly above the strip.
    fn pum_anchor(&self, snap: &Snapshot, metrics: &CellMetrics) -> (f64, Option<f64>) {
        if snap.pum.grid < 0 {
            let prefix = format!("{}{}", snap.cmdline.prompt, snap.cmdline.firstc);
            let byte = usize::try_from(snap.pum.col).unwrap_or(0);
            let cols = cmdline_ui::cmdline_columns(&prefix, &snap.cmdline.text(), byte);
            return (cols as f64 * metrics.cell_w, None);
        }
        let grid = u64::try_from(snap.pum.grid).unwrap_or(0);
        let panes = self.panes.borrow();
        let Some(pane) = panes.values().find(|p| p.grid.get() == Some(grid)) else {
            return (0.0, None);
        };
        let Some(bounds) = pane.area.compute_bounds(&self.container) else {
            return (0.0, None);
        };
        let rect = self.pane_grid_rect(&pane.area, self.pane_cap(pane.full_width.get()));
        let col = snap.pum.col.max(0) as f64;
        let row = snap.pum.row.max(0) as f64;
        (
            f64::from(bounds.x()) + rect.x + col * metrics.cell_w,
            Some(f64::from(bounds.y()) + rect.y + row * metrics.cell_h),
        )
    }

    /// Paints the message toast: an opaque band in the editor's own background with a
    /// low-contrast edge, carrying the visible slice of the message lines with each
    /// chunk in its own highlight.
    fn draw_toast(&self, cr: &cairo::Context, width: f64, height: f64) {
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        let snap = core.read_snapshot();
        let metrics = &self.metrics;
        let base = snap.highlights.resolve(0);
        let fg = base.fg.unwrap_or(FALLBACK_FG);
        let bg = base.bg.unwrap_or(FALLBACK_BG);
        fill_surface(cr, width, height, fg, bg);

        let (lines, view) = self.toast_layout(&snap);
        let pad = cmdline_ui::SURFACE_PADDING_PX;
        for (i, line) in lines.iter().skip(view.first).take(view.len).enumerate() {
            let y = (i as f64).mul_add(metrics.cell_h, pad);
            let mut x = pad;
            for chunk in line {
                let style = snap.highlights.resolve(chunk.attr_id);
                let chunk_fg = style.fg.unwrap_or(fg);
                let cells = draw_cells(cr, metrics, x, y, &chunk.text, chunk_fg, &style);
                x += cells as f64 * metrics.cell_w;
            }
        }
    }

    /// Paints the completion popup: one row per visible item, the selected row drawn
    /// in reverse video so the selection reads without a theme ACCENT colour, which
    /// this front-end has no way to obtain — it resolves a light/dark preference
    /// ([`mod@crate::appearance`]) and takes no colour from the GTK theme at all.
    fn draw_pum(&self, cr: &cairo::Context, width: f64, height: f64) {
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        let snap = core.read_snapshot();
        let metrics = &self.metrics;
        let base = snap.highlights.resolve(0);
        let fg = base.fg.unwrap_or(FALLBACK_FG);
        let bg = base.bg.unwrap_or(FALLBACK_BG);
        fill_surface(cr, width, height, fg, bg);

        let (selected, view, cols) = self.pum_layout(&snap);
        let pad = cmdline_ui::SURFACE_PADDING_PX;

        for (i, item) in snap
            .pum
            .items
            .iter()
            .skip(view.first)
            .take(view.len)
            .enumerate()
        {
            let y = (i as f64).mul_add(metrics.cell_h, pad);
            let is_selected = selected == Some(view.first + i);
            let text_fg = if is_selected {
                if width > 0.0 {
                    cr.set_source_rgb(
                        f64::from(fg.r) / RGB_MAX,
                        f64::from(fg.g) / RGB_MAX,
                        f64::from(fg.b) / RGB_MAX,
                    );
                    cr.rectangle(pad, y, width - 2.0 * pad, metrics.cell_h);
                    cr.fill().expect("cairo pum selection fill failed");
                }
                bg
            } else {
                fg
            };
            let label = cmdline_ui::pum_item_label(item);
            let shown = cmdline_ui::clip_to_cells(&label, cols);
            draw_cells(cr, metrics, pad, y, shown, text_fg, &base);
        }
    }

    /// Applies a scroll gesture on the toast, moving its window back through the older
    /// lines. Returns whether anything moved.
    ///
    /// The delta is routed through the same seam a pane's is: `mouse::scroll_threshold`
    /// picks the per-`gdk::ScrollUnit` threshold and a carried [`ScrollAccumulator`]
    /// turns it into whole line steps, so a `ScrollUnit::Surface` device's many sub-line
    /// deltas park a carry instead of stepping a line per callback, and one flick moves
    /// as many lines as it earned. The accumulator is this surface's own rather than a
    /// [`PaneScroll`]: the toast has no target grid, so the reset-on-grid-change rule
    /// `PaneScroll` exists for would have nothing to compare. The non-finite and
    /// zero-delta cases are `ScrollAccumulator::consume`'s and are not re-stated here.
    ///
    /// The step count becomes an offset through [`cmdline_ui::toast_scroll_next`].
    ///
    /// **The surface is re-placed before the draw is queued.** [`place_toast`] sizes the
    /// box from the widest VISIBLE line, and this gesture is deliberately never
    /// forwarded to core, so no render wake follows it: a `queue_draw` on its own would
    /// repaint longer lines into a box measured for shorter ones and clip them
    /// mid-glyph until some unrelated flush arrived.
    ///
    /// The gesture is CONSUMED by the caller either way, which is the front-end half of
    /// core's toast-dismissal rule: `InputEvent::is_toast_dismissing` counts a scroll as
    /// dismissing, so a scroll forwarded from over the toast would clear the message the
    /// user was scrolling.
    ///
    /// [`place_toast`]: PaneInner::place_toast
    fn scroll_toast(&self, dy: f64, unit: gdk::ScrollUnit) -> bool {
        let threshold = mouse::scroll_threshold(unit, self.metrics.cell_h);
        let mut acc = self.toast_scroll_acc.get();
        let steps = acc.consume(dy, threshold);
        self.toast_scroll_acc.set(acc);
        if steps == 0 {
            return false;
        }
        let lines = self.toast_lines.get();
        let available = f64::from(self.pane_area.height().max(0));
        let budget = cmdline_ui::toast_budget_rows(available, self.metrics.cell_h);
        let next = cmdline_ui::toast_scroll_next(self.toast_scroll.get(), steps, lines, budget);
        if next == self.toast_scroll.get() {
            return false;
        }
        self.toast_scroll.set(next);
        let snap = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return true;
            };
            core.read_snapshot()
        };
        self.reflow_toast(&snap);
        self.toast_area.queue_draw();
        true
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
    /// but every inner `gtk::Paned` [`build_chain`] created is DESTROYED here, on
    /// every call — and a `GtkPaned` is `focusable` by default
    /// (`gtk_paned_init` calls `gtk_widget_set_focusable (…, TRUE)`, GTK 4.22.4
    /// `gtk/gtkpaned.c:1510`). So a divider that held GTK focus would be destroyed
    /// with no focus-return, which is the SAME wedge the pane areas' missing
    /// `focusable(true)` prevents structurally. Hence the guard below: if focus is
    /// anywhere inside `pane_area` when the teardown starts, it is parked on the
    /// persistent `cmdline_area` afterwards. See this module's "Focus" section and
    /// `crates/wolf-gnome/src/README.md`.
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

/// What the widget builders need besides the layout they are walking: the bound
/// panes to reuse a `DrawingArea` from, and the live tree every divider closure
/// reads its fraction out of.
///
/// One value rather than two parameters, following the [`GridTarget`] precedent —
/// it keeps [`build_chain`] under clippy's argument-count threshold without an
/// `#[allow]`.
struct BuildCtx<'a> {
    /// The per-pane widgets, keyed by [`PaneId`].
    panes: &'a HashMap<PaneId, PaneWidgets>,
    /// The live pane tree, shared into every divider closure.
    tree: &'a Rc<RefCell<PaneTree>>,
}

/// Recursively builds the GTK widget for a [`PaneLayout`], reusing each leaf's
/// `DrawingArea` by id. Returns `None` for a leaf whose pane is not (yet) bound. An
/// n-ary split is rendered as a RIGHT-LEANING chain of binary `gtk::Paned`s (see
/// [`build_chain`]).
///
/// `path` is this node's address in the tree — the root-to-here list of child
/// indices, `&[]` at the root — which is what lets each paned name the divider it
/// is, in the coordinates [`PaneTree::divider_fraction`] speaks.
fn build_layout_widget(
    layout: &PaneLayout,
    ctx: &BuildCtx<'_>,
    path: &[usize],
) -> Option<gtk::Widget> {
    match layout {
        // The HOST, never the bare `area`: the web view is the host's overlay child,
        // so parenting the host is what carries a live preview through a rebuild.
        PaneLayout::Leaf(id) => ctx
            .panes
            .get(id)
            .map(|p| p.host.clone().upcast::<gtk::Widget>()),
        PaneLayout::Split {
            orientation,
            children,
            ..
        } => {
            // Orientation::Vertical (side by side) -> a HORIZONTAL gtk::Paned
            // (children left/right); Horizontal (stacked) -> a VERTICAL paned.
            let gtk_orient = match orientation {
                Orientation::Vertical => gtk::Orientation::Horizontal,
                Orientation::Horizontal => gtk::Orientation::Vertical,
            };
            build_chain(gtk_orient, children, ctx, path, 0)
        }
    }
}

/// Renders the `children` of one n-ary split as a RIGHT-LEANING chain of binary
/// `gtk::Paned`s: the first child is the `start` child of a paned whose `end` child
/// is the chain over the remaining children. Unbound leaves are skipped: a `None`
/// start collapses to the end chain and vice versa.
///
/// `path` addresses the SPLIT being rendered and `boundary` counts how many of its
/// children this recursion has already peeled off, so the paned built here IS the
/// divider `(path, boundary)` — the identity [`PaneTree::divider_fraction`] and
/// [`PaneTree::set_divider_fraction`] take. `children` is the split's suffix
/// `[boundary..]`, and the fraction that divider sits at is its head's share of
/// that suffix ([`crate::layout::split_head_fraction`], reached from the tree
/// through [`PaneTree::divider_fraction`]): each divider governs its head child
/// against everything the chain nests beneath it, not against the adjacent sibling.
/// Equal thirds therefore give an outer 1/3 divider over an inner 1/2 one.
///
/// No position is set here, and the split's weights are deliberately not a
/// parameter. A paned has no travel before its first allocation, so the only honest
/// position is the one [`install_paned_position`] derives from the live tree on each
/// `max-position` notify — the first of which arrives with that allocation — and the
/// tree is therefore the only thing that ever reads those weights.
fn build_chain(
    gtk_orient: gtk::Orientation,
    children: &[PaneLayout],
    ctx: &BuildCtx<'_>,
    path: &[usize],
    boundary: usize,
) -> Option<gtk::Widget> {
    if children.len() == 1 {
        return build_layout_widget(&children[0], ctx, &child_path(path, boundary));
    }

    let start = build_layout_widget(&children[0], ctx, &child_path(path, boundary));
    let end = build_chain(gtk_orient, &children[1..], ctx, path, boundary + 1);

    let (start, end) = match (start, end) {
        (Some(start), Some(end)) => (start, end),
        // One side is entirely unbound: collapse to whichever side has a widget.
        (start, end) => return start.or(end),
    };

    let paned = gtk::Paned::new(gtk_orient);
    paned.set_hexpand(true);
    paned.set_vexpand(true);
    paned.set_shrink_start_child(false);
    paned.set_shrink_end_child(false);
    paned.set_start_child(Some(&start));
    paned.set_end_child(Some(&end));
    // `gtk_orient`, not a read-back `paned.orientation()`: the axis is decided here, so passing it
    // down keeps one source of truth.
    install_paned_position(&paned, gtk_orient, ctx.tree, path.to_vec(), boundary);
    Some(paned.upcast::<gtk::Widget>())
}

/// A paned's own extent along the axis its divider travels: `width()` for a
/// horizontal paned, `height()` for a vertical one.
///
/// This is what a divider fraction is a proportion OF (see
/// [`geometry::divider_position`]), and it is deliberately not `max_position`: that
/// excludes the handle and the end child's minimum, so scaling by it makes a fresh
/// equal-weight split come out lopsided by exactly that minimum.
fn paned_span(paned: &gtk::Paned, axis: gtk::Orientation) -> i32 {
    match axis {
        gtk::Orientation::Vertical => paned.height(),
        _ => paned.width(),
    }
}

/// The path of child `index` under the split addressed by `path`.
fn child_path(path: &[usize], index: usize) -> Vec<usize> {
    let mut out = Vec::with_capacity(path.len() + 1);
    out.extend_from_slice(path);
    out.push(index);
    out
}

/// The per-paned state the two divider closures share.
///
/// On a resize GTK rescales and clamps the position and queues `position`, then
/// `max-position`, in one notify freeze, and GLib dispatches a frozen queue in REVERSE.
/// So the `max-position` re-apply runs first and re-arms `last_max` and `last_span` at
/// the new values, and GTK's queued `position` notify then passes them. `last_position`
/// is what refuses it: without it a clamp is written back as a drag, and a grow after a
/// shrink that clamped no longer returns the share or weight the user left.
struct DividerGuard {
    /// Set around this module's own `set_position` calls. `set_position` emits
    /// `notify::position` SYNCHRONOUSLY, so without it the re-apply would read its
    /// own write back as a user drag.
    applying: Cell<bool>,
    /// The `max-position` the last re-apply ran against. A `notify::position` whose
    /// maximum has moved since is one GTK produced while re-allocating, ahead of the
    /// re-apply. It does not refuse the clamp of a resize, whose notify GLib
    /// dispatches after the re-apply has re-armed it.
    last_max: Cell<i32>,
    /// The paned's SPAN at the last re-apply, alongside `last_max`. The span is what
    /// [`geometry::divider_position`] scales by, so a `notify::position` whose span
    /// has moved is one GTK produced mid-resize and would read back as a fraction of
    /// an extent the re-apply never used.
    last_span: Cell<i32>,
    /// The position the share or weight accounts for: the last re-apply's, or the last
    /// accepted drag's. A `notify::position` at it changes nothing a drag could have,
    /// and it is the one GTK's queued notify reports after the re-apply.
    last_position: Cell<i32>,
}

impl DividerGuard {
    /// A guard that has applied nothing yet, so no `notify::position` reads as a drag.
    fn new() -> Rc<Self> {
        Rc::new(Self {
            applying: Cell::new(false),
            last_max: Cell::new(0),
            last_span: Cell::new(0),
            last_position: Cell::new(0),
        })
    }

    /// Sets `position` as this module's own write, arming the staleness gate at the
    /// `max` and `span` it was derived against and at the position GTK then holds.
    fn apply(&self, p: &gtk::Paned, max: i32, span: i32, position: i32) {
        self.last_max.set(max);
        self.last_span.set(span);
        self.applying.set(true);
        p.set_position(position);
        self.applying.set(false);
        self.last_position.set(p.position());
    }

    /// The span a `notify::position` was a user drag against, or `None` for this
    /// module's own write, a notify GTK produced mid-resize, or one at the position the
    /// share or weight already accounts for. An accepted drag's position is recorded
    /// before the caller writes it, so the caller writes nothing else first.
    ///
    /// The span joins `max` in the staleness gate because a position is read back as a
    /// proportion of it: a notify mid-resize would store a fraction of an extent the
    /// re-apply never used.
    fn drag_span(&self, p: &gtk::Paned, axis: gtk::Orientation) -> Option<i32> {
        if self.applying.get() {
            return None;
        }
        let position = p.position();
        if position == self.last_position.get() {
            return None;
        }
        let max = p.max_position();
        let span = paned_span(p, axis);
        if max <= 0 || max != self.last_max.get() || span != self.last_span.get() {
            return None;
        }
        self.last_position.set(position);
        Some(span)
    }
}

/// Ties one `gtk::Paned` to the divider `(path, boundary)` in `tree`, in both
/// directions.
///
/// **Tree to widget.** On every `max-position` notify the divider's position is
/// re-derived from the tree's current fraction. Re-applying on every notify rather
/// than once is load-bearing: the nested multi-pass allocation reports an
/// intermediate maximum before settling, and a window or container resize changes it
/// again, so re-deriving each time is what converges and keeps every child a
/// proportional, non-collapsed size. Reading the LIVE tree each time (rather than a
/// ratio captured when the widget was built) is what makes a user's drag survive
/// that re-apply.
///
/// **Widget to tree.** A `notify::position` that is not this module's own write,
/// whose `max-position` and SPAN have both held still, and whose position is not the
/// one the tree already accounts for, is a user drag, and is written into the tree
/// through [`PaneTree::set_divider_fraction`]. The last test refuses the clamp GTK
/// queues on a resize (see [`DividerGuard`]), so a weight survives it. That is what
/// puts a drag on the save path (see this module's "Layout persistence" section).
/// The span is the quantity [`geometry::divider_position`] scales by, so it belongs
/// in that staleness gate beside the maximum rather than being trusted to move with
/// it — a resize can change one without the other.
///
/// Two rules here are not stylistic:
///
/// - The `applying` check comes BEFORE any tree borrow. `set_position` emits
///   `notify::position` synchronously, so a `Ref` still held from the re-apply plus
///   a `borrow_mut` here is a `RefCell` PANIC rather than a warning. Every borrow is
///   taken and dropped in its own statement, per the crate's borrow discipline.
/// - The write-back rebuilds NOTHING — no [`PaneInner::rebuild_pane_area`], no
///   redraw, no snapshot request. A rebuild destroys every paned, including the one
///   holding the live gesture. The widget already shows the new position; only the
///   tree is behind. The drag reaches the store on the next render wake anyway,
///   because resizing a pane resizes its grid.
fn install_paned_position(
    paned: &gtk::Paned,
    axis: gtk::Orientation,
    tree: &Rc<RefCell<PaneTree>>,
    path: Vec<usize>,
    boundary: usize,
) {
    let guard = DividerGuard::new();

    {
        let tree = tree.clone();
        let guard = guard.clone();
        let path = path.clone();
        paned.connect_notify_local(Some("max-position"), move |p, _| {
            let max = p.max_position();
            let span = paned_span(p, axis);
            // Both guards precede arming the staleness gate: a pass that applied nothing must not record
            // `last_max`/`last_span`, or the next notify reads as a user drag.
            if max <= 0 || span <= 0 {
                return;
            }
            // Its own statement: the `Ref` must be gone before any GTK call, which
            // can re-enter this module through `notify::position`.
            let fraction = tree.borrow().divider_fraction(&path, boundary);
            let Some(fraction) = fraction else {
                return;
            };
            let position = geometry::divider_position(p.min_position(), max, span, fraction);
            guard.apply(p, max, span, position);
        });
    }

    {
        let tree = tree.clone();
        paned.connect_notify_local(Some("position"), move |p, _| {
            // Before any borrow: this notify can arrive synchronously from the re-apply's own
            // `set_position`, which `drag_span` refuses first.
            let Some(span) = guard.drag_span(p, axis) else {
                return;
            };
            let Some(fraction) = geometry::divider_span_fraction(p.position(), span) else {
                return;
            };
            tree.borrow_mut()
                .set_divider_fraction(&path, boundary, fraction);
        });
    }
}

/// The drawer's divider: a vertical `gtk::Paned` with `editor` (the tree's widget) as
/// its start child and `drawer` (the drawer's host) as its end child, its position tied
/// to the tab's `share` by [`install_drawer_divider`].
///
/// Neither child shrinks below its request, which is what holds both at
/// [`PaneInner::make_pane_area`]'s pane floor: the drawer's limits are the tree
/// dividers' own, through GTK's `[min_position, max_position]`.
fn build_drawer_paned(
    editor: &gtk::Widget,
    drawer: &gtk::Widget,
    share: &Rc<Cell<DrawerShare>>,
) -> (gtk::Paned, Rc<DividerGuard>) {
    let paned = gtk::Paned::new(gtk::Orientation::Vertical);
    paned.set_hexpand(true);
    paned.set_vexpand(true);
    paned.set_shrink_start_child(false);
    paned.set_shrink_end_child(false);
    paned.set_start_child(Some(editor));
    paned.set_end_child(Some(drawer));
    let guard = install_drawer_divider(&paned, share);
    (paned, guard)
}

/// Ties the drawer's paned to the tab's [`DrawerShare`] in both directions, under
/// the rules [`install_paned_position`] gives for a tree divider: the share takes the
/// tree's place, and a drag writes it rather than a weight.
///
/// Every `max-position` notify re-derives the position from the share, so a resize
/// keeps the drawer's share and a drag is never snapped back. A `notify::position` that
/// [`DividerGuard::drag_span`] calls a drag is written into the share, and the
/// write-back rebuilds nothing, as a tree divider's does not. `drag_span` refuses the
/// clamp GTK queues on a shrink, so a grow back returns the share the user dragged to.
fn install_drawer_divider(paned: &gtk::Paned, share: &Rc<Cell<DrawerShare>>) -> Rc<DividerGuard> {
    let guard = DividerGuard::new();
    {
        let guard = guard.clone();
        let share = share.clone();
        paned.connect_notify_local(Some("max-position"), move |p, _| {
            reapply_drawer_divider(p, &guard, share.get());
        });
    }
    {
        let guard = guard.clone();
        let share = share.clone();
        paned.connect_notify_local(Some("position"), move |p, _| {
            let Some(span) = guard.drag_span(p, gtk::Orientation::Vertical) else {
                return;
            };
            let mut next = share.get();
            next.drag_to(p.position(), span);
            share.set(next);
        });
    }
    guard
}

/// Sets the drawer's paned to `share`'s position against its current limits and span.
/// A no-op before the paned's first allocation, so it arms no staleness gate.
fn reapply_drawer_divider(p: &gtk::Paned, guard: &DividerGuard, share: DrawerShare) {
    let max = p.max_position();
    let span = paned_span(p, gtk::Orientation::Vertical);
    if max <= 0 || span <= 0 {
        return;
    }
    guard.apply(p, max, span, share.position(p.min_position(), max, span));
}

/// The desktop UI FAMILY named by a GTK `gtk-font-name` string, or `None` when
/// there is no usable one.
///
/// **The family is taken and everything else in the string is discarded**, which
/// the signature cannot say. The SIZE goes because wolf's own size math owns the
/// strip's line boxes — [`statusbar_layout`](crate::statusbar_layout) reserves the
/// band's height from the two sizes alone — so adopting the desktop's point size
/// would move the strip. The STYLE and WEIGHT words go because bold-when-active is
/// the whole active/inactive signal on the primary line: a `gtk-font-name` of
/// `"Cantarell Bold 11"` must not bold an inactive pane's filename.
///
/// **`None` means "no override", not "a default family".** This crate names no
/// family of its own, so an absent or unusable setting leaves the strip on the base
/// description's family rather than substituting one here.
///
/// The trim-and-empty guard makes the seam total, in the shape
/// [`secondary_font_size`](crate::statusbar_layout::secondary_font_size)'s
/// `is_finite` check does, so nothing downstream has to reason about a blank family
/// reaching `set_family` and then Pango's own fallback. It does NOT carry the
/// obvious inputs, measured rather than assumed: `from_string("")` and
/// `from_string("   ")` answer a description naming no family at all, so `family()`
/// is already `None`, and `"  Cantarell  11 "` is trimmed by Pango itself. What it
/// does carry is a family Pango DOES return that is blank — `"\u{00a0}"` comes back
/// as `Some("\u{00a0}")`, and Rust trims it to nothing.
fn ui_font_family(gtk_font_name: Option<&str>) -> Option<String> {
    let desc = pango::FontDescription::from_string(gtk_font_name?);
    let family = desc.family()?;
    let trimmed = family.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_owned())
}

/// The strip font for one of the statusbar's two lines: `base` with an absolute size
/// of `size_px` DEVICE PIXELS, a bold weight when `bold`, and `family` overriding the
/// base's family when it is `Some` — the only one of the three that is optional.
///
/// **`set_absolute_size`, not `set_size`, and the difference is deliberate.**
/// [`CellMetrics::for_font`] uses `set_size` because that is a POINT size and
/// changing it would change how the GRID face is rasterized — which every OCR
/// assertion in the smoke suite rides on. That argument does not transfer to a font
/// no assertion reads: the strip's line boxes, padding and gap are already in
/// device pixels (which is why [`CellMetrics::size_px`] exists), so measuring its
/// font in the same unit keeps the whole strip in one unit. At the 96 dpi this
/// crate assumes the two spellings give the same physical size; above it they would
/// not, which is subsumed by the crate's recorded absence of HiDPI handling.
fn strip_font(
    base: &pango::FontDescription,
    family: Option<&str>,
    size_px: f64,
    bold: bool,
) -> pango::FontDescription {
    let mut font = base.clone();
    if let Some(family) = family {
        font.set_family(family);
    }
    font.set_absolute_size(size_px * f64::from(pango::SCALE));
    if bold {
        font.set_weight(pango::Weight::Bold);
    }
    font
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

/// The byte offset of `</head>` in a rendered preview document, or `None` when the
/// document has no head at all (an empty string, which is what
/// `WolfCore::render_preview` answers on an RPC failure, is the common case).
///
/// `0` is never a real answer — the render always opens with a
/// `<!doctype html><html><head>` prologue — which is what lets
/// [`PaneWidgets::head_len`] use it as its "nothing loaded" sentinel.
fn head_offset(html: &str) -> Option<usize> {
    html.find("</head>")
}

/// The INNER html of a rendered preview document's `<body>`, or `None` when the
/// document does not have the renderer's fixed wrapper shape.
///
/// FIRST-open, LAST-close, and the asymmetry is deliberate: raw HTML passes straight
/// through pulldown-cmark, so a Markdown source can put a literal `</body>` into the
/// rendered body — but the wrapper's own closing tag is always the LAST one, and any
/// `<body` in content is always AFTER the wrapper's opening tag.
///
/// A SCAN, not a parse. The body is returned byte for byte, never sanitized or
/// re-encoded: the `.wolf-src` position markers are looked up by id and the inline
/// `style="color:#…"` highlight spans are what a re-render actually changes.
fn body_inner(html: &str) -> Option<&str> {
    let open = html.find("<body")?;
    let start = open + html[open..].find('>')? + 1;
    let end = html.rfind("</body>")?;
    if end < start {
        return None;
    }
    Some(&html[start..end])
}

/// `body` as a JavaScript string literal whose VALUE is `body`'s JSON text, ready to
/// embed in [`preview_swap_script`]'s `JSON.parse(…)`.
///
/// **Encoded TWICE, and both halves are load-bearing.** The inner
/// `serde_json::to_string` turns the html into a JSON text; the outer one turns that
/// text into a JS string literal. The script's `JSON.parse` undoes exactly the inner
/// encoding, so what reaches the DOM is `body` byte for byte.
///
/// Dropping either half is a runtime failure, not a style change, and it was
/// MEASURED: with one encoding, the literal's value is the html itself, and
/// `JSON.parse` on html throws `SyntaxError: JSON Parse error: Unrecognized token '<'`
/// on the very first swap — the preview then silently keeps showing the previous
/// document while the user types.
///
/// What the encoding buys is that an arbitrary document is safe to embed: `"` and
/// `\` and every control character (a newline becomes `\n`) are escaped, so an
/// apostrophe, a quote, a backslash or a literal `</script>` anywhere in the user's
/// prose is inert — this is JS SOURCE handed to `evaluate_javascript`, never HTML, so
/// `</script>` has nothing to close. **Never build such a script by concatenation.**
///
/// The two replacements close JSON's one gap as a JS literal: U+2028 and U+2029 are
/// legal raw inside a JSON string but are LINE TERMINATORS to a JavaScript grammar
/// before ES2019, where they would end the literal mid-string. Escaping them keeps
/// the value identical and removes the dependency on the engine's conformance —
/// applied to the OUTER text, since that is the one the JS parser reads.
fn preview_swap_payload(body: &str) -> Result<String, serde_json::Error> {
    let json = serde_json::to_string(body)?;
    Ok(serde_json::to_string(&json)?
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029"))
}

/// The body-swap script, over an already-encoded `literal` carrying the new body's
/// inner html (see [`preview_swap_payload`]).
///
/// The children are moved into a `DocumentFragment` by a `while (doc.body.firstChild)`
/// loop and committed with ONE `replaceChildren(frag)` — deliberately **not**
/// `replaceChildren.apply(body, Array.from(...))`, which spreads every top-level node
/// as an argument: a long README has thousands of them, and
/// `Function.prototype.apply` can throw `RangeError` on exactly the documents where
/// the swap matters most.
fn preview_swap_script(literal: &str) -> String {
    format!(
        "(function () {{ \
           var doc = new DOMParser().parseFromString(JSON.parse({literal}), \"text/html\"); \
           if (!doc.body || !document.body) {{ return; }} \
           var frag = document.createDocumentFragment(); \
           while (doc.body.firstChild) {{ frag.appendChild(doc.body.firstChild); }} \
           document.body.replaceChildren(frag); \
         }})();"
    )
}

/// Hands `uri` to the platform's URI launcher — the desktop portal on a session
/// that has one, `xdg-open`'s equivalent otherwise — and PRINTS on failure.
///
/// Shared by the two places that ask the desktop to open something: this module's
/// [`PaneInner::on_preview_link`], for a foreign-scheme link clicked inside a
/// preview ([`preview_link::PreviewLink::OpenExternally`]), and
/// `shell::AppShell::preview_in_browser`, for core's loopback address. One function
/// rather than two because the failure diagnostic is the whole observable behaviour
/// on a host with no browser, and two copies would drift into two different
/// diagnostics for the same failure. It lives here rather than in a module of its
/// own because `shell` already depends on `pane_view`, so the direction stays
/// acyclic.
///
/// `what` names the caller in the printed line, which is what tells the two apart
/// in a captured stderr log. The launch is ASYNCHRONOUS: `launch` returns as soon as
/// the request is made, and the callback carries the portal's answer, so nothing on
/// this path blocks the GTK main thread.
///
/// `parent` is the toplevel the portal parents its chooser on; `None` is legal and
/// only costs the dialog its parent window.
pub(crate) fn launch_uri(parent: Option<&gtk::Window>, uri: &str, what: &str) {
    let launcher = gtk::UriLauncher::new(uri);
    // Owned before the closure, because the callback outlives this frame.
    let uri = uri.to_string();
    let what = what.to_string();
    launcher.launch(parent, gio::Cancellable::NONE, move |result| {
        if let Err(err) = result {
            eprintln!("wolf-gnome: {what} launch failed for {uri}: {err}");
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

/// Fills an overlay surface: the editor's own background, then a one-pixel edge.
///
/// The background is a per-frame snapshot value, which is the reason both surfaces
/// are painted rather than being widgets — a theme-owned widget background cannot be
/// the colour Neovim just reported. The edge is a blend rather than a second theme
/// colour, so a surface stays legible against a buffer of the same background
/// without introducing a colour from outside the snapshot.
fn fill_surface(cr: &cairo::Context, width: f64, height: f64, fg: Rgb, bg: Rgb) {
    cr.set_source_rgb(
        f64::from(bg.r) / RGB_MAX,
        f64::from(bg.g) / RGB_MAX,
        f64::from(bg.b) / RGB_MAX,
    );
    cr.rectangle(0.0, 0.0, width, height);
    cr.fill().expect("cairo surface background fill failed");

    let edge = statusbar_layout::blend(fg, bg, SURFACE_EDGE_ALPHA);
    cr.set_source_rgb(
        f64::from(edge.r) / RGB_MAX,
        f64::from(edge.g) / RGB_MAX,
        f64::from(edge.b) / RGB_MAX,
    );
    cr.set_line_width(SURFACE_EDGE_PX);
    cr.rectangle(
        SURFACE_EDGE_PX / 2.0,
        SURFACE_EDGE_PX / 2.0,
        (width - SURFACE_EDGE_PX).max(0.0),
        (height - SURFACE_EDGE_PX).max(0.0),
    );
    cr.stroke().expect("cairo surface edge stroke failed");
}

/// Computes the cmdline strip's pixel height from the cell height.
fn strip_height(cell_h: f64) -> i32 {
    let h = (cell_h * CMDLINE_STRIP_ROWS)
        .ceil()
        .clamp(1.0, f64::from(i32::MAX));
    #[allow(
        clippy::cast_possible_truncation,
        reason = "h is clamped to [1, i32::MAX] and ceil'd, so the cast is exact and in range"
    )]
    {
        h as i32
    }
}

/// Picks the window to bind the first pane to: the window `active_win` names, once a
/// flush has reported its visible window grid, else `None`.
///
/// It never falls back to another window: `wolf_active_win` can arrive before the flush
/// that adds its window, and the wake that flush brings binds the active one.
fn pick_initial_window(snap: &Snapshot) -> Option<(i64, u64)> {
    let aw = snap.active_win?;
    snap.windows
        .values()
        .find(|w| w.win == aw && w.grid >= MIN_WINDOW_GRID && !w.hidden)
        .map(|w| (w.win, w.grid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wolf_core::WinInfo;

    /// One [`preview_swap_payload`] row: a body, and the reason it is here.
    struct PayloadCase {
        desc: &'static str,
        body: &'static str,
    }

    /// How many named rows the payload table carries.
    ///
    /// It is the ARRAY'S LENGTH in the type below, not something a runtime assertion
    /// compares against: dropping a row is then a compile error rather than a check
    /// that could itself be edited away. The rows are not a sample — each names one
    /// character class that can end a JS string literal early — so losing one silently
    /// is exactly the failure to prevent.
    const NAMED_PAYLOAD_ROWS: usize = 9;

    /// Every character class that can end a JavaScript string literal early, plus the
    /// two that end it early only in JS and not in JSON.
    ///
    /// The bodies are what a Markdown document really produces: an apostrophe in
    /// prose, a quoted phrase, a Windows path in a fenced block, a paragraph break,
    /// and — because pulldown-cmark passes raw HTML straight through — a literal
    /// `</script>`.
    const PAYLOAD_CASES: [PayloadCase; NAMED_PAYLOAD_ROWS] = [
        PayloadCase {
            desc: "empty: the render answers this on an RPC failure",
            body: "",
        },
        PayloadCase {
            desc: "ordinary html, no escaping needed at all",
            body: "<h1>plain</h1>",
        },
        PayloadCase {
            desc: "an APOSTROPHE in prose",
            body: "<p>don't</p>",
        },
        PayloadCase {
            desc: "a DOUBLE QUOTE, which is the literal's own delimiter",
            body: "<p>she said \"go\"</p>",
        },
        PayloadCase {
            desc: "a BACKSLASH, which is the literal's own escape character",
            body: "<pre><code>C:\\Users\\wolf</code></pre>",
        },
        PayloadCase {
            desc: "a NEWLINE: a raw one ends a JS string literal",
            body: "<p>one</p>\n<p>two</p>",
        },
        PayloadCase {
            desc: "a literal </script>, which pulldown-cmark passes straight through",
            body: "<p>text</p><script>alert(1)</script>",
        },
        PayloadCase {
            desc: "U+2028 LINE SEPARATOR: legal raw in JSON, a line terminator in JS",
            body: "<p>before\u{2028}after</p>",
        },
        PayloadCase {
            desc: "U+2029 PARAGRAPH SEPARATOR: U+2028's twin, and just as fatal",
            body: "<p>before\u{2029}after</p>",
        },
    ];

    /// [`preview_swap_payload`] produces a well-formed JS string literal whose
    /// DOUBLE decode is the body, byte for byte.
    ///
    /// ## What "well-formed JS string literal" means here, executably
    ///
    /// JSON's string grammar is a subset of JavaScript's with exactly one gap: U+2028
    /// and U+2029 are legal raw inside a JSON string but are LINE TERMINATORS to a
    /// JavaScript grammar before ES2019, where they end the literal mid-string. So
    /// `serde_json::from_str::<String>` parsing the payload, plus the absence of those
    /// two code points and of any raw line break, is the whole property — checked
    /// against a real JSON parser rather than by eyeballing the escaping.
    ///
    /// ## The two decodes, and why the first must NOT return the body
    ///
    /// The inner `serde_json::to_string` turns the html into JSON TEXT; the outer one
    /// turns that text into a JS string literal, whose VALUE is therefore JSON text
    /// rather than html — and [`preview_swap_script`]'s `JSON.parse` is what undoes
    /// the inner encoding at the far end. `assert_ne!(once, body)` is the row that
    /// states that: with a single encoding the literal's value IS the html, `JSON.parse`
    /// is handed `<`, and every swap throws `SyntaxError: JSON Parse error:
    /// Unrecognized token '<'` while the preview silently keeps showing the previous
    /// document. That was a measured bug, not a hypothetical.
    ///
    /// **`</script>` is deliberately NOT escaped**, and its row asserts only the round
    /// trip. The payload is JS SOURCE handed to `evaluate_javascript`, never HTML
    /// injected into a `<script>` element, so there is no element for it to close.
    ///
    /// Falsifier: replace the body with a single `serde_json::to_string`. Every row
    /// fails at the `assert_ne!`, and the rows carrying `<` fail the second decode as
    /// well — which is the same pair of symptoms the real defect produced.
    #[test]
    fn preview_swap_payload_double_encodes_and_round_trips() {
        // The row count is enforced by [`PAYLOAD_CASES`]' own type, so there is no
        // arity assertion here: one would be a tautology against the same constant.
        for case in &PAYLOAD_CASES {
            let (desc, body) = (case.desc, case.body);
            let payload = preview_swap_payload(body).unwrap_or_else(|e| {
                panic!(
                    "preview_swap_payload({body:?}) failed to encode ({e}) — {desc}. Both encodings \
                     are infallible for a `&str`, so an error here means the function does \
                     something other than encode a string."
                )
            });

            // --- well-formedness of the LITERAL --------------------------------
            assert!(
                payload.starts_with('"') && payload.ends_with('"') && payload.len() >= 2,
                "preview_swap_payload({body:?}) produced {payload:?}, which is not delimited by \
                 double quotes — {desc}. It is interpolated into `JSON.parse({{literal}})` as JS \
                 SOURCE, so anything that is not a complete string literal is a syntax error in the \
                 whole swap script."
            );
            for (name, ch) in [
                ("a raw newline", '\n'),
                ("a raw carriage return", '\r'),
                ("U+2028 LINE SEPARATOR", '\u{2028}'),
                ("U+2029 PARAGRAPH SEPARATOR", '\u{2029}'),
            ] {
                assert!(
                    !payload.contains(ch),
                    "preview_swap_payload({body:?}) left {name} raw in {payload:?} — {desc}. All \
                     four are LINE TERMINATORS to a JavaScript grammar before ES2019, so each ends \
                     the literal mid-string and turns the swap script into a syntax error. JSON \
                     escapes the first two for us; the last two it does NOT, which is exactly what \
                     the two explicit replacements are for."
                );
            }

            // --- the first decode: JSON text, NOT the body ---------------------
            let once: String = serde_json::from_str(&payload).unwrap_or_else(|e| {
                panic!(
                    "preview_swap_payload({body:?}) produced {payload:?}, which a JSON parser \
                     rejects ({e}) — {desc}. JSON's string grammar is a subset of JavaScript's, so \
                     a payload JSON cannot read is a payload JavaScript cannot read either."
                )
            });
            assert_ne!(
                once, body,
                "preview_swap_payload({body:?}) produced a literal whose VALUE is the body itself \
                 — {desc}. That is the SINGLE-ENCODING defect: `preview_swap_script` hands this \
                 value to `JSON.parse`, which is then parsing html and throws `Unrecognized token \
                 '<'` on the very first swap, leaving the previous document on screen while the \
                 user types. The value must be the body's JSON TEXT, which the script's `JSON.parse` \
                 decodes."
            );

            // --- the second decode: the body, byte for byte --------------------
            let twice: String = serde_json::from_str(&once).unwrap_or_else(|e| {
                panic!(
                    "the value of preview_swap_payload({body:?}) is {once:?}, which is not JSON text \
                     ({e}) — {desc}. `preview_swap_script`'s `JSON.parse` performs exactly this \
                     decode in the web view, so what fails here fails there."
                )
            });
            assert_eq!(
                twice, body,
                "double-decoding preview_swap_payload({body:?}) gave {twice:?} — {desc}. The two \
                 encodings and the script's one `JSON.parse` must compose to the identity, or the \
                 document that reaches the DOM is not the document `render_preview` produced."
            );
        }
    }

    /// The payload and the script are ONE mechanism: the script's `JSON.parse` is what
    /// undoes the payload's inner encoding.
    ///
    /// Property: [`preview_swap_script`] embeds the literal verbatim, inside a
    /// `JSON.parse(` call. Without this, deleting the `JSON.parse` from the script
    /// would leave [`preview_swap_payload_double_encodes_and_round_trips`] green while
    /// the web view was handed JSON text as if it were html — the two halves are only
    /// correct together, so the pairing is asserted rather than assumed.
    ///
    /// Falsifier: drop `JSON.parse(` from [`preview_swap_script`], or embed the literal
    /// through anything that rewrites it.
    #[test]
    fn preview_swap_script_parses_the_literal_it_is_given() {
        let body = "<p>she said \"go\"</p>";
        let payload = preview_swap_payload(body).expect("encoding a &str cannot fail");
        let script = preview_swap_script(&payload);

        assert!(
            script.contains(&format!("JSON.parse({payload})")),
            "preview_swap_script did not embed the payload inside a `JSON.parse(...)` call. The \
             payload is DOUBLE encoded precisely because this parse undoes the inner half: without \
             it the DOMParser is handed JSON text — quotes, backslash escapes and all — and \
             renders the document's source instead of the document. Script was:\n{script}"
        );
        assert!(
            script.contains("replaceChildren"),
            "preview_swap_script no longer commits through `replaceChildren`. The body swap is what \
             preserves the reader's scroll offset (measured: 2000 px preserved in 24 of 24 against \
             0 in 24 of 24 for a full `load_html`), and this assertion is what keeps this test from \
             passing against a script that merely parses the payload and drops it. Script \
             was:\n{script}"
        );
    }

    // --- The head guard: the two functions below decide three of the four conditions of
    // `PaneInner::load_preview_document`'s in-place branch, and nothing else executes them.

    /// The Markdown fixture the real-renderer tests below render. Prose and a heading:
    /// enough for a non-empty body, and carrying none of the head markers those tests
    /// assert are ABSENT from a carved body.
    const RENDER_SOURCE: &str = "# Alfa bravo\n\nCharlie delta echo.\n";

    /// A second source, differing from [`RENDER_SOURCE`] in LENGTH as well as content,
    /// so two documents cannot agree on a head offset by coincidence.
    const RENDER_SOURCE_OTHER: &str = "## Foxtrot\n\nGolf hotel india juliett kilo.\n";

    /// A document from the REAL renderer, in the exact configuration
    /// `WolfCore::render_preview` calls it with: `PreviewTheme::Default` and
    /// `WidthMode::Full`. Using the real one is the point — every claim these tests
    /// make about "the head" is a claim about `wolf-core`'s output, so measuring it
    /// against a hand-typed prologue would measure the fixture instead.
    fn rendered(source: &str) -> String {
        wolf_core::markdown::render_html(
            source,
            wolf_core::markdown::PreviewTheme::Default,
            wolf_core::markdown::WidthMode::Full,
        )
    }

    /// [`head_offset`] answers the POSITION of `</head>`, and `None` for a document
    /// that has no head — so `0` is free to mean "nothing loaded" in
    /// [`PaneWidgets::head_len`].
    ///
    /// Property, over the real renderer's output: `Some(n)` with `n != 0` and the
    /// document reading `</head>` at `n`. Two of the guard's four fall-backs rest on
    /// exactly this. A first load into a view is recognised by the recorded offset
    /// being the `0` sentinel, which a real document must therefore never produce; and
    /// a document with no `</head>` — the empty string is the common case, being what
    /// `WolfCore::render_preview` answers on an RPC failure — is refused outright.
    ///
    /// The `starts_with` assertion is what stops this passing on a function that finds
    /// something else. `find("<head>")` also answers a non-zero `Some`, and the guard
    /// built on it would compare OPENING-tag positions, which are identical in every
    /// possible document: the head could then change freely and the swap would still
    /// fire, putting a new body under a stylesheet that moved.
    ///
    /// Falsifier: `html.find("<head>")` — the `starts_with` row fails. Second
    /// falsifier: `Some(html.find("</head>").unwrap_or(0))`, the "simplify the Option
    /// away" edit — both `None` rows fail.
    #[test]
    fn head_offset_answers_the_head_position_and_never_the_sentinel() {
        let html = rendered(RENDER_SOURCE);
        let offset = head_offset(&html).unwrap_or_else(|| {
            panic!(
                "head_offset found no `</head>` in a {} byte document from the real renderer. \
                 Nothing crashes when that happens — the guard simply falls back forever, which is \
                 a preview that re-loads its whole ~1 MB document on every keystroke and throws \
                 the reader back to the top each time.",
                html.len()
            )
        });

        assert_ne!(
            offset, 0,
            "head_offset answered 0 for a document from the real renderer. `PaneWidgets::head_len` \
             uses 0 as its NOTHING-LOADED sentinel, so a real document producing it would be read \
             as a first load on every wake and the body swap would never fire at all."
        );
        assert!(
            html[offset..].starts_with("</head>"),
            "head_offset answered {offset}, where the document reads {:?} rather than `</head>`. \
             The guard compares this number across renders to decide the head has not MOVED, so a \
             number that points at anything constant — `<head>`'s own position is the likely edit \
             — makes that comparison hold for every document and swaps a body under a stylesheet \
             that changed.",
            html.get(offset..offset + 16).unwrap_or("<end of document>")
        );

        let empty = head_offset("");
        assert_eq!(
            empty, None,
            "head_offset(\"\") answered a position. The empty string is what \
             `WolfCore::render_preview` answers on an RPC failure, so it arrives here on any \
             timeout — and any number would let the guard's `offset == recorded` test succeed \
             against a document that does not exist."
        );

        let headless = head_offset("<html><body><p>one</p></body></html>");
        assert_eq!(
            headless, None,
            "head_offset answered a position for a document with a body and no head. A document \
             with no `</head>` has no head to compare against, so the swap must not be permitted \
             into it: the branch leaves the committed head in place, and here there is none."
        );
    }

    /// The recorded head offset moves when the HEAD moves, and not when the body does
    /// — measured against the real renderer rather than assumed of it.
    ///
    /// `crates/wolf-core/src/nvim.rs` documents the rendered `<head>` as BYTE-IDENTICAL
    /// on every call, and that is the premise `load_preview_document`'s
    /// `offset == recorded` test stands on. It is a claim about a DEPENDENCY, so it is
    /// measured here against `wolf_core::markdown::render_html` in the configuration
    /// `render_preview` uses: two different sources give one offset, while the same
    /// source at `WidthMode::Capped` — the one parameter whose CSS lands in the head —
    /// gives a different one. Without the second half the first is satisfied by a
    /// function that answers a constant.
    ///
    /// What this does not establish, and what no test of this function can: the guard
    /// compares an OFFSET, so a head that changed without changing LENGTH is invisible
    /// to it. That is why the invariant is `wolf-core`'s to keep, and why adding a
    /// theme or width parameter to `render_preview` costs the swap.
    ///
    /// Falsifier: return `Some(html.len())`. Every render then records a different
    /// number, `offset == recorded` never holds on a live edit, and the swap silently
    /// degrades to the full `load_html` the measurement in this module exists to avoid
    /// — a regression nothing else here reddens, and one whose only symptom is the
    /// reader losing their place on every keystroke.
    #[test]
    fn head_offset_moves_only_when_the_head_moves() {
        let one = rendered(RENDER_SOURCE);
        let two = rendered(RENDER_SOURCE_OTHER);

        let (body_one, body_two) = (body_inner(&one), body_inner(&two));
        assert_ne!(
            body_one, body_two,
            "the two fixture sources rendered to the same BODY, so the offsets below could agree \
             for a reason that has nothing to do with the head. Change RENDER_SOURCE_OTHER."
        );

        let (head_one, head_two) = (head_offset(&one), head_offset(&two));
        assert_eq!(
            head_one, head_two,
            "two documents from the real renderer, differing only in their source, report \
             different `</head>` offsets. `crates/wolf-core/src/nvim.rs` documents that head as \
             byte-identical on every call, and this is that premise made executable: if it does \
             not hold, every live edit falls back to a full `load_html`. Suspect a new \
             non-constant in `render_html`'s head — a timestamp, a source-derived title, a \
             per-render theme — before suspecting this function."
        );

        let capped = wolf_core::markdown::render_html(
            RENDER_SOURCE,
            wolf_core::markdown::PreviewTheme::Default,
            wolf_core::markdown::WidthMode::Capped,
        );
        let head_capped = head_offset(&capped);
        assert_ne!(
            head_one, head_capped,
            "the same source rendered at `WidthMode::Full` and at `WidthMode::Capped` reports the \
             SAME `</head>` offset, although the width mode's CSS is emitted INTO the head. The \
             guard's whole job is to notice a head that moved, so with these equal it would swap a \
             fresh body in under the previous stylesheet and the document would render at the \
             wrong width until something forced a full load."
        );
    }

    /// [`body_inner`] carves the rendered document's BODY, and none of the ~1 MB head
    /// that precedes it.
    ///
    /// Property, over the real renderer's output: the returned slice is the document's
    /// tail up to the wrapper's closing tags, it carries the rendered markdown, and it
    /// carries no `@font-face`, no `<style`, no `<body` and no `</head>` — the four
    /// head markers that would appear if the first-`<body` scan had landed anywhere but
    /// the wrapper's own start tag.
    ///
    /// That the head contains no `<body` is a PREMISE about `wolf-core`, not a property
    /// of this function, and this is where it is measured rather than assumed: the head
    /// embeds the font licences inside an HTML comment, and `wolf-core`'s
    /// `the_notices_cannot_terminate_an_html_comment` checks those texts for `<!--`,
    /// `-->` and `--!>` and for nothing else. A licence bump that introduced the five
    /// characters `<body` reddens this test — see
    /// [`body_inner_starts_inside_a_head_that_carries_a_literal_body_tag`] for what the
    /// function does in that case.
    ///
    /// Falsifiers, either alone: scan for `<style` instead of `<body`, and the slice
    /// arrives carrying the inlined base64 faces; or drop the `find('>')? + 1` so the
    /// slice opens on the start tag itself, which the `<body` row catches.
    #[test]
    fn body_inner_carves_the_real_documents_body_and_none_of_its_head() {
        let html = rendered(RENDER_SOURCE);
        let inner = body_inner(&html).unwrap_or_else(|| {
            panic!(
                "body_inner carved nothing out of a {} byte document from the real renderer, so \
                 the guard falls back to a full `load_html` on every keystroke. Either the \
                 renderer stopped emitting the fixed `<body …>` wrapper this scan depends on, or \
                 the scan stopped matching it.",
                html.len()
            )
        });

        assert!(
            html.ends_with(&format!("{inner}</body></html>")),
            "the carved body is not the document's tail up to its closing tags, so the slice's END \
             is wrong: `rfind(\"</body>\")` is what places it, and the wrapper's close is always \
             the document's last one. Carved {} bytes out of {}.",
            inner.len(),
            html.len()
        );
        assert!(
            inner.contains("delta"),
            "the carved body does not contain a word of the rendered source, so it is not the body \
             at all — this is the row that keeps the four absence checks below from holding \
             vacuously against an empty slice. Carved: {inner:?}"
        );

        for (what, needle) in [
            ("the inlined base64 faces", "@font-face"),
            ("the stylesheet element", "<style"),
            ("a body START TAG", "<body"),
            ("the head's own closing tag", "</head>"),
        ] {
            assert!(
                !inner.contains(needle),
                "the carved body carries {needle:?} — {what} — so the scan started inside the \
                 HEAD. What reaches the live document is then ~1 MB of stylesheet adopted as \
                 content, on the second load into a view and never on the first, which is the \
                 shape of defect this whole branch is most able to hide. Carved {} bytes out of \
                 {}.",
                inner.len(),
                html.len()
            );
        }
    }

    /// One [`body_inner`] row: a document, the carve it must produce, and the reason
    /// the row is here.
    struct BodyCase {
        desc: &'static str,
        html: &'static str,
        want: Option<&'static str>,
    }

    /// How many named rows the carve table carries — the ARRAY'S length, for exactly
    /// the reason [`NAMED_PAYLOAD_ROWS`] is: dropping a row is a compile error rather
    /// than a check that could itself be edited away.
    const NAMED_BODY_ROWS: usize = 8;

    /// The first-open / last-close asymmetry, and every shape the carve refuses.
    ///
    /// Rows 2 and 3 are the asymmetry itself, stated in the only inputs that can tell
    /// the two scans apart: a document whose CONTENT carries a literal `</body>`, and
    /// one whose content carries a literal `<body …>`. Both are reachable — raw HTML
    /// passes straight through pulldown-cmark — and neither is exotic in a Markdown
    /// file about HTML.
    const BODY_CASES: [BodyCase; NAMED_BODY_ROWS] = [
        BodyCase {
            desc: "the wrapper shape, with nothing unusual inside it",
            html: "<html><head></head><body class=\"wolf-markdown\"><p>one</p></body></html>",
            want: Some("<p>one</p>"),
        },
        BodyCase {
            desc: "LAST close: a literal </body> in the CONTENT stays inside the carve",
            html: "<html><head></head><body class=\"wolf-markdown\"><p>a</p></body>\
                   <p>b</p></body></html>",
            want: Some("<p>a</p></body><p>b</p>"),
        },
        BodyCase {
            desc: "FIRST open: a literal <body ...> in the CONTENT stays inside the carve",
            html: "<html><head></head><body class=\"wolf-markdown\"><p>a</p>\
                   <body id=\"x\"><p>b</p></body></html>",
            want: Some("<p>a</p><body id=\"x\"><p>b</p>"),
        },
        BodyCase {
            desc: "empty: the render answers this on an RPC failure",
            html: "",
            want: None,
        },
        BodyCase {
            desc: "a head and no body at all",
            html: "<html><head></head></html>",
            want: None,
        },
        BodyCase {
            desc: "a start tag no `>` ever closes",
            html: "<html><head></head><body class=\"wolf-markdown\"",
            want: None,
        },
        BodyCase {
            desc: "a start tag with no matching close",
            html: "<html><head></head><body><p>one</p></html>",
            want: None,
        },
        BodyCase {
            desc: "the close BEFORE the open, which is refused rather than reversed",
            html: "</body><body><p>one</p>",
            want: None,
        },
    ];

    /// [`body_inner`] opens at the FIRST `<body` and closes at the LAST `</body>`, and
    /// refuses every document that does not have the wrapper shape.
    ///
    /// The asymmetry is the decision this test exists for, and it is not symmetric by
    /// accident: the wrapper's closing tag is always the document's last one, so
    /// `rfind` is right there; and any `<body` in CONTENT is always after the wrapper's
    /// opening tag, so `find` is right there. Reversing either one is a silent
    /// truncation that only appears for documents carrying the other tag in their
    /// prose, which is why both rows carry one.
    ///
    /// The last row is the `end < start` refusal. Without it that pair would index a
    /// reversed range and panic inside a draw-driven refresh, which takes the window
    /// down rather than the preview.
    ///
    /// Falsifiers, one per direction: `rfind("</body>")` → `find("</body>")` fails row
    /// 2, and `find("<body")` → `rfind("<body")` fails row 3. Deleting the `end < start`
    /// guard turns row 8 into a panic rather than a failed comparison.
    #[test]
    fn body_inner_opens_at_the_first_body_and_closes_at_the_last() {
        // The row count is enforced by [`BODY_CASES`]' own type, so there is no arity
        // assertion here: one would be a tautology against the same constant.
        for case in &BODY_CASES {
            let (desc, html, want) = (case.desc, case.html, case.want);
            let got = body_inner(html);
            assert_eq!(
                got, want,
                "body_inner({html:?}) — {desc}. A wrong `Some` is swapped into the live document \
                 as content and a wrong `None` costs a full `load_html` (and the reader's scroll \
                 position) on every keystroke, so neither direction is the safe one."
            );
        }
    }

    /// A document whose HEAD carries a literal `<body` is carved from INSIDE the head,
    /// and the head guard cannot notice.
    ///
    /// This states what the function DOES rather than that it is safe, because it is
    /// not: `wolf_core::markdown::render_html` embeds the font licences in an HTML
    /// comment in the head, and `wolf-core`'s
    /// `the_notices_cannot_terminate_an_html_comment` checks those texts for `<!--`,
    /// `-->` and `--!>` and for nothing else. A licence bump introducing the five
    /// characters `<body` moves the carve's start into the head — and the second
    /// assertion is the reason that is worse than it sounds: the head offset is
    /// unchanged, so a CONSISTENTLY wrong carve passes `offset == recorded` on every
    /// render and the guard degrades to nothing. `wolf-core`'s
    /// `markup_in_stylesheet_failure` names the same hazard for the stylesheets, which
    /// it does guard; the licence texts are the half nothing covers.
    ///
    /// [`body_inner_carves_the_real_documents_body_and_none_of_its_head`] is what
    /// measures that today's head does not trip it.
    ///
    /// It has no falsifier in production, which is deliberate: the edit that reddens it
    /// is the FIX — starting the scan after `</head>` — at which point delete this test
    /// and rewrite the paragraph of [`body_inner`]'s doc it belongs to.
    #[test]
    fn body_inner_starts_inside_a_head_that_carries_a_literal_body_tag() {
        fn hazard(body: &str) -> String {
            format!(
                "<html><head><!-- font licence FAQ: put the font in <body> -->\
                 <style>@font-face{{}}</style></head>\
                 <body class=\"wolf-markdown\">{body}</body></html>"
            )
        }

        // What the carve is: the comment's terminator, the stylesheet, `</head>` and the real body tag
        // arriving as content, with the genuine body on the end.
        const CARVED_FROM_THE_HEAD: &str =
            " --><style>@font-face{}</style></head><body class=\"wolf-markdown\"><p>one</p>";

        let one = hazard("<p>one</p>");
        let carved = body_inner(&one);
        assert_eq!(
            carved,
            Some(CARVED_FROM_THE_HEAD),
            "body_inner did not carve from the FIRST `<body` in the whole document. If the scan \
             was deliberately moved past `</head>`, this test has done its job: delete it, and \
             rewrite the first-open paragraph of `body_inner`'s doc, which promises this \
             behaviour. If it was not deliberate, the carve now depends on the head's contents in \
             some new way, which is worse than either fixed rule. Document was:\n{one}"
        );

        let two = hazard("<p>two</p>");
        let (head_one, head_two) = (head_offset(&one), head_offset(&two));
        assert_eq!(
            head_one, head_two,
            "the two hazard documents report different head offsets, which would make this test's \
             point moot rather than making the hazard safe. The point is that they agree: the head \
             guard compares `</head>`'s position, that position is unmoved by a body edit, and a \
             carve that is CONSISTENTLY wrong therefore passes the guard on every render — so the \
             stylesheet is swapped in as content on the second load and forever after."
        );
    }

    // --- The statusbar strip's font: `ui_font_family` and `strip_font` are pure
    // `pango::FontDescription` calls, so neither family named below need be installed.

    /// The synthetic base's family — the face the strip keeps when the desktop names
    /// no usable one. A monospace name, because that is what the editor's own
    /// description carries, and deliberately not [`OVERRIDE_FAMILY`].
    const BASE_FAMILY: &str = "DejaVu Sans Mono";

    /// The family the desktop asks for. Its one requirement is being distinguishable
    /// from [`BASE_FAMILY`]: an override that cannot be told from the base makes every
    /// loop-2 family row hold whether or not `set_family` runs at all.
    const OVERRIDE_FAMILY: &str = "Cantarell";

    /// The base description's size, in POINTS — set through `set_size`, which is the
    /// spelling [`CellMetrics::for_font`] uses for the grid face. It is a point size
    /// on purpose; see the SIZE UNIT paragraph of [`statusbar_font_family_table`].
    const BASE_POINT_SIZE: i32 = 14;

    /// One [`ui_font_family`] row: a `gtk-font-name` setting, the family it must
    /// yield, and the reason the row is here.
    struct FamilyCase {
        desc: &'static str,
        gtk_font_name: Option<&'static str>,
        want: Option<&'static str>,
    }

    /// How many named rows the family table carries — the ARRAY'S length, for exactly
    /// the reason [`NAMED_PAYLOAD_ROWS`] is: dropping a row is a compile error rather
    /// than a check that could itself be edited away. Row 5 is the row that most needs
    /// that protection, being the only one the trim-and-empty guard answers to.
    const NAMED_FAMILY_ROWS: usize = 10;

    /// Every shape a `gtk-font-name` arrives in, and what each one settles.
    ///
    /// The settings are real: GTK's own built-in default is `"Sans 10"`, GNOME ships
    /// `"Cantarell 11"`, and anyone who has typed a weight into
    /// `org.gnome.desktop.interface font-name` produces row 8's shape.
    const FAMILY_CASES: [FamilyCase; NAMED_FAMILY_ROWS] = [
        FamilyCase {
            // `gtk::Settings::default()` answers None with no display, which is the
            // path every headless run takes.
            desc: "no setting at all",
            gtk_font_name: None,
            want: None,
        },
        FamilyCase {
            // Coverage, not a falsifier: Pango parses this to a description naming no
            // family, so `family()` is already None. See the first non-claim.
            desc: "an empty setting",
            gtk_font_name: Some(""),
            want: None,
        },
        FamilyCase {
            // Same as the row above, and green under the same edits — the second
            // non-claim is what says so.
            desc: "a whitespace-only setting",
            gtk_font_name: Some("   "),
            want: None,
        },
        FamilyCase {
            // Measured: Pango reads this as a size-only description — family None,
            // size 11264 units — so the size is what must NOT come through.
            desc: "a size with no family",
            gtk_font_name: Some("11"),
            want: None,
        },
        FamilyCase {
            // The input that makes the trim-and-empty guard load-bearing: Pango returns a no-break space as
            // a family, and only Rust's Unicode `trim` reduces it to nothing before `set_family`.
            desc: "a NO-BREAK SPACE, the one blank family Pango really returns",
            gtk_font_name: Some("\u{00a0}"),
            want: None,
        },
        FamilyCase {
            desc: "the ordinary GNOME setting",
            gtk_font_name: Some("Cantarell 11"),
            want: Some("Cantarell"),
        },
        FamilyCase {
            // A second family, so a hardcoded answer cannot satisfy both this row and
            // the one above it.
            desc: "a different family",
            gtk_font_name: Some("Inter 11"),
            want: Some("Inter"),
        },
        FamilyCase {
            // Style and weight words are dropped: bold marks the active pane, so a Bold desktop font must
            // not bold an inactive pane's filename.
            desc: "style and weight words are dropped",
            gtk_font_name: Some("Cantarell Bold Italic 11"),
            want: Some("Cantarell"),
        },
        FamilyCase {
            // A MULTI-WORD family with no size, which is what says the parse is
            // Pango's: `split_whitespace().next()` answers "DejaVu" here.
            desc: "a two-word family survives whole",
            gtk_font_name: Some("DejaVu Sans"),
            want: Some("DejaVu Sans"),
        },
        FamilyCase {
            // Measured: Pango trims this itself; the row pins that the guard duplicates none of Pango's work.
            desc: "a padded setting, which Pango trims itself",
            gtk_font_name: Some("  Cantarell  11 "),
            want: Some("Cantarell"),
        },
    ];

    /// One [`strip_font`] row: the family override, pixel size and bold flag handed to
    /// it, and the properties the resulting description must carry.
    struct StripCase {
        desc: &'static str,
        family: Option<&'static str>,
        size_px: f64,
        bold: bool,
        want_family: &'static str,
        want_units: f64,
        size_tol: f64,
    }

    /// How many named rows the strip-font table carries — the ARRAY'S length, for the
    /// reason [`NAMED_PAYLOAD_ROWS`] is.
    const NAMED_STRIP_ROWS: usize = 4;

    /// The three properties [`strip_font`] applies, in the four combinations that tell
    /// them apart: family overridden and not, bold and not, whole pixels and not.
    const STRIP_CASES: [StripCase; NAMED_STRIP_ROWS] = [
        StripCase {
            // The row that names the direction of a family failure: it is the only one
            // that stays green when `set_family` is deleted.
            desc: "no override, so the base's family survives",
            family: None,
            size_px: 28.0,
            bold: false,
            want_family: BASE_FAMILY,
            // 28.0 * pango::SCALE, which is exact in both f64 and pango units.
            want_units: 28672.0,
            size_tol: 0.0,
        },
        StripCase {
            desc: "an override replaces the base's family",
            family: Some(OVERRIDE_FAMILY),
            size_px: 28.0,
            bold: false,
            want_family: OVERRIDE_FAMILY,
            want_units: 28672.0,
            size_tol: 0.0,
        },
        StripCase {
            // The active primary line, overridden and bold: the only row a hardcoded `set_weight(Bold)`
            // passes, which makes the other three name that edit.
            desc: "the active pane's primary line, overridden and bold",
            family: Some(OVERRIDE_FAMILY),
            size_px: 28.0,
            bold: true,
            want_family: OVERRIDE_FAMILY,
            want_units: 28672.0,
            size_tol: 0.0,
        },
        StripCase {
            // Under a 28 px primary `secondary_font_size` gives 22.4; 22.4 * 1024 is not a whole pango unit,
            // hence a one-unit tolerance, which tuning the literal would hide.
            desc: "a fractional pixel size, which cannot land on a whole pango unit",
            family: Some(OVERRIDE_FAMILY),
            size_px: 22.4,
            bold: false,
            want_family: OVERRIDE_FAMILY,
            want_units: 22937.6,
            size_tol: 1.0,
        },
    ];

    /// [`ui_font_family`] answers the FAMILY a `gtk-font-name` names and nothing else,
    /// and [`strip_font`] applies that family, an absolute pixel size and the bold flag
    /// to one line of the strip.
    ///
    /// The two are one mechanism and are pinned together. The first decides WHETHER the
    /// strip takes the desktop's family; the second decides whether that family reaches
    /// the description without disturbing the two properties wolf keeps for itself. The
    /// SIZE is wolf's because [`statusbar_layout`](crate::statusbar_layout) reserves the
    /// band's height from the sizes alone, so adopting the desktop's would move the
    /// strip, the grid rect's origin and every measured constant the OCR smokes carry.
    /// The WEIGHT is wolf's because bold-when-active is the entire active/inactive
    /// signal on the primary line.
    ///
    /// SIZE UNIT is not a duplicate of SIZE. `size()` reads the same number whether it
    /// was set as points or as pixels, so a revert to `set_size` keeps the number and
    /// changes the UNIT — to one that is dpi-dependent, against line boxes measured in
    /// device pixels. `is_size_absolute()` is what tells the two apart, and the base
    /// carries a POINT size precisely so that flag cannot be inherited from it.
    ///
    /// `set_absolute_size` stores INTEGER pango units, so `size_px * SCALE` is not
    /// always a reachable expectation: `22.4 * 1024` is `22937.6` and the stored value
    /// is a whole number either side of it. That is why each row carries its own
    /// tolerance — exact on the whole-pixel rows, one unit on the fractional one —
    /// rather than a literal tuned until it passed, which would bury the rounding
    /// instead of naming it.
    ///
    /// FALSIFYING EDITS. Each names the edit and the rows it fires on.
    ///
    /// - Delete `set_family` from [`strip_font`]: loop-2 rows 2, 3 and 4 fail on
    ///   FAMILY while row 1 stays green, which is what names the failure as the
    ///   OVERRIDE rather than as a base that went missing.
    /// - Delete `set_absolute_size`: all four loop-2 rows fail on SIZE, the clone
    ///   carrying the base's point size — which SIZE UNIT would catch as well, were the
    ///   row to get that far. Family and weight stay green, naming the size alone.
    /// - Drop the `* pango::SCALE`: all four rows fail on SIZE with the pixel count
    ///   itself, a strip a thousandth of its intended height.
    /// - Hardcode `set_weight(Bold)`: loop-2 rows 1, 2 and 4 fail on WEIGHT and row 3
    ///   stays green — bold is not a constant, and an inactive pane's filename must not
    ///   be bold.
    /// - Drop the trim-and-empty guard in [`ui_font_family`]: loop-1 row 5 fails, and
    ///   rows 2, 3 and 4 stay green. Read the first non-claim before reading anything
    ///   more into that.
    /// - Replace the Pango parse with `split_whitespace().next()`: loop-1 row 9 fails,
    ///   a two-word family arriving as its first word.
    ///
    /// THREE NON-CLAIMS, so nobody reads more into these rows than they hold.
    ///
    /// Rows 2 and 3 (`""` and `"   "`) do NOT prove the trim-and-empty guard, measured
    /// rather than predicted: `FontDescription::from_string` parses both to a
    /// description naming no family, so `family()` answers `None` and the function has
    /// returned before the guard is reached — delete the guard and both rows stay
    /// GREEN. What they prove alone is that a blank setting yields no override at all,
    /// which is worth a row because the alternative is `set_family("")` and Pango's own
    /// fallback choosing the strip's face. The guard itself is row 5's to catch, and
    /// row 5's alone.
    ///
    /// Row 10 (`"  Cantarell  11 "`) proves nothing about the guard either. Pango trims
    /// it before the guard sees it, so the row's claim is the narrower one that the
    /// trim adds no behaviour of its own on padded input.
    ///
    /// Neither loop reaches `build`, so nothing here says the strip's descriptions are
    /// built from the DESKTOP's family: that read goes through `gtk::Settings`, which
    /// needs a display. What this table pins is the seam's behaviour, not its wiring;
    /// the wiring is the smoke suite's, where the strip is drawn for real.
    #[test]
    fn statusbar_font_family_table() {
        // The row counts are enforced by the two arrays' own types, so there is no
        // arity assertion here: one would be a tautology against the same constants.
        for case in &FAMILY_CASES {
            let (desc, gtk_font_name, want) = (case.desc, case.gtk_font_name, case.want);
            let got = ui_font_family(gtk_font_name);
            assert_eq!(
                got.as_deref(),
                want,
                "FAMILY: case {desc} — ui_font_family({gtk_font_name:?}) = {got:?}, want {want:?}. \
                 A family where `None` is expected reaches `set_family`, which hands Pango a name \
                 it cannot match and lets Pango's fallback pick the strip's face; a `None` where a \
                 family is expected leaves the strip on the editor's monospace face, which is the \
                 whole behaviour under test. A family carrying a size or a weight word means the \
                 parse kept more of the setting than the FAMILY, and a size adopted from the \
                 desktop would move the strip's height."
            );
        }

        let mut base = pango::FontDescription::new();
        base.set_family(BASE_FAMILY);
        base.set_size(BASE_POINT_SIZE * pango::SCALE);

        // PREMISES about the synthetic base, measured rather than assumed. Each is what
        // makes some row below able to fail at all.
        assert_ne!(
            base.family().as_deref(),
            Some(OVERRIDE_FAMILY),
            "the base description is already in {OVERRIDE_FAMILY:?}, so the override rows below \
             cannot tell a `set_family` that ran from one that did not, and deleting the override \
             would leave them green. Change BASE_FAMILY or OVERRIDE_FAMILY so the two differ."
        );
        assert_ne!(
            base.weight(),
            pango::Weight::Bold,
            "the base description is already Bold, so the three non-bold rows below cannot tell an \
             untouched weight from a hardcoded `set_weight(Bold)` — the bold-when-active signal \
             would then be untested. A fresh `FontDescription` given only a family and a size is \
             expected to carry a non-Bold weight; suspect Pango's defaults before this test."
        );
        assert!(
            !base.is_size_absolute(),
            "the base was built with `set_size`, a POINT size, yet reports an ABSOLUTE one. The \
             SIZE UNIT assertion below would then hold for a `strip_font` that sets no size at \
             all, since the flag would arrive with the clone. Suspect Pango's `set_size` before \
             suspecting this test."
        );
        let base_units = f64::from(base.size());

        for case in &STRIP_CASES {
            let (desc, family, size_px, bold) = (case.desc, case.family, case.size_px, case.bold);
            let (want_family, want_units, size_tol) =
                (case.want_family, case.want_units, case.size_tol);
            let font = strip_font(&base, family, size_px, bold);

            let got_family = font.family();
            assert_eq!(
                got_family.as_deref(),
                Some(want_family),
                "FAMILY: case {desc} — strip_font(base, {family:?}, {size_px}, {bold}) is set in \
                 {got_family:?}, want {want_family:?}. {BASE_FAMILY:?} where an override is \
                 expected means `set_family` never runs and the strip stays on the editor's \
                 monospace face whatever the desktop asks for; an override where {BASE_FAMILY:?} \
                 is expected means a `None` family substitutes a face of this crate's choosing \
                 instead of leaving the base's alone."
            );

            let got_units = f64::from(font.size());
            assert!(
                (got_units - want_units).abs() <= size_tol,
                "SIZE: case {desc} — strip_font(base, {family:?}, {size_px}, {bold}) measures \
                 {got_units} pango units, want {want_units} within {size_tol}. {base_units} means \
                 the base's own size survived and no size was applied; {size_px} means the pixel \
                 count reached Pango unscaled, i.e. a missing `* pango::SCALE`, which is a strip \
                 painted a thousandth of its intended height. Any other number is a size this \
                 crate did not ask for, and the strip's reserved band would no longer fit it."
            );
            assert!(
                font.is_size_absolute(),
                "SIZE UNIT: case {desc} — strip_font(base, {family:?}, {size_px}, {bold}) carries \
                 a POINT size, not an absolute one. `size()` reads the same number either way, so \
                 this flag is the only thing that distinguishes `set_absolute_size` from the \
                 `set_size` the base was built with: the strip's line boxes, padding and gap are \
                 all device pixels, and a point size makes the text's height dpi-dependent against \
                 them."
            );

            let want_weight = if bold {
                pango::Weight::Bold
            } else {
                base.weight()
            };
            let got_weight = font.weight();
            assert_eq!(
                got_weight, want_weight,
                "WEIGHT: case {desc} — strip_font(base, {family:?}, {size_px}, {bold}) is \
                 {got_weight:?}, want {want_weight:?}. Bold on a row asking for bold={bold} breaks \
                 the active/inactive signal: every pane's filename then reads as active, or none \
                 does. A weight that is neither Bold nor the base's own means `strip_font` sets a \
                 weight nobody asked it for."
            );
        }
    }

    /// One [`pick_initial_window`] row: the snapshot's active window and its window grids
    /// as `(grid, win)` pairs, and the binding the first pane must get.
    struct InitialWindowCase {
        desc: &'static str,
        active_win: Option<i64>,
        windows: &'static [(u64, i64)],
        want: Option<(i64, u64)>,
    }

    /// How many named rows the initial-window table carries — the ARRAY'S length, for the
    /// reason [`NAMED_PAYLOAD_ROWS`] is.
    const NAMED_INITIAL_WINDOW_ROWS: usize = 3;

    /// The active window binds, and nothing else does while it has no grid.
    const INITIAL_WINDOW_CASES: [InitialWindowCase; NAMED_INITIAL_WINDOW_ROWS] = [
        InitialWindowCase {
            desc: "G1: the active window binds, though another window has a lower grid",
            active_win: Some(1001),
            windows: &[(2, 1000), (3, 1001)],
            want: Some((1001, 3)),
        },
        InitialWindowCase {
            desc: "G2: no active window is known yet, so nothing binds",
            active_win: None,
            windows: &[(2, 1000)],
            want: None,
        },
        InitialWindowCase {
            desc: "G3: a wolf_active_win that outran the flush adding its window binds nothing",
            active_win: Some(1001),
            windows: &[(2, 1000)],
            want: None,
        },
    ];

    /// [`pick_initial_window`] binds the first pane to Neovim's active window only, as
    /// `specs/terminal-panes.md` requires of both front-ends, and refuses every snapshot
    /// in which that window has no grid yet.
    #[test]
    fn pick_initial_window_binds_only_the_active_window() {
        let mut failures = Vec::new();
        for case in &INITIAL_WINDOW_CASES {
            let snap = Snapshot {
                active_win: case.active_win,
                windows: case
                    .windows
                    .iter()
                    .map(|&(grid, win)| {
                        (
                            grid,
                            WinInfo {
                                grid,
                                win,
                                ..WinInfo::default()
                            },
                        )
                    })
                    .collect(),
                ..Snapshot::default()
            };
            let got = pick_initial_window(&snap);
            if got != case.want {
                failures.push(format!(
                    "case {}: active_win {:?} over windows {:?} (grid, win) must bind {:?}, got \
                     {got:?}",
                    case.desc, case.active_win, case.windows, case.want
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "pick_initial_window bound a window other than Neovim's active one, so the first \
             pane would type where Neovim's focus is not:\n{}",
            failures.join("\n")
        );
    }
}

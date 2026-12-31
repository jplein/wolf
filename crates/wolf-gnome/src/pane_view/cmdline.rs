//! The command-line strip and the two overlay surfaces above it, the toast and the completion
//! popup, each painted from its folded snapshot field and sized to its content on every wake.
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
//! The other two are overlay surfaces above the strip, which `tab_view.rs` adds to the tab
//! page's `gtk::Overlay` through [`super::PaneHandle::toast_widget`] /
//! [`super::PaneHandle::pum_widget`]:
//! [`PaneInner::toast_area`] paints [`Snapshot::toast`] ([`PaneInner::draw_toast`])
//! and [`PaneInner::pum_area`] paints [`Snapshot::pum`] ([`PaneInner::draw_pum`]).

use adw::prelude::*;

use wolf_core::{Rgb, Snapshot, ToastChunk};

use crate::cmdline_ui::{self, PumView, ToastView};
use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::mouse;
use crate::page_host::PageKind;
use crate::page_presentation;
use crate::render::{draw_cells, draw_cmdline_row, FALLBACK_BG, FALLBACK_FG};
use crate::statusbar_layout;
use crate::CellMetrics;

use super::{px, PaneInner, RGB_MAX};

/// Height of the cmdline strip, in grid rows.
const CMDLINE_STRIP_ROWS: f64 = 1.0;

/// Width of the edge drawn around the toast and the completion popup, in pixels.
const SURFACE_EDGE_PX: f64 = 1.0;

/// How far the surfaces' edge is blended from the editor background towards its
/// foreground. Low enough to read as a separator rather than as content.
const SURFACE_EDGE_ALPHA: f64 = 0.35;

impl PaneInner {
    /// Paints the native command-line strip.
    ///
    /// Under `ext_messages` (which implicitly enables `ext_cmdline` and sets
    /// `cmdheight=0`) the outer grid 1 empties, so this paints from the folded
    /// [`Snapshot::cmdline`] rather than grid 1's last row: the dialog `prompt`,
    /// then `firstc`, then the flattened cmdline text, drawn on its cells with a caret at
    /// the byte position `pos`. [`cmdline_ui::cmdline_view`] scrolls a line wider than the
    /// strip so the caret stays on it.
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
    pub(super) fn draw_cmdline(&self, cr: &cairo::Context, width: f64) {
        // A SIBLING of `draw.pane` in the draw family, never a child of it: the
        // strip is its own widget with its own draw func.
        let _guard = frame_metrics::scope(Bucket::DrawCmdline);
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        let snap = core.read_snapshot();
        let metrics = self.metrics();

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
        let (line, _, caret) = cmdline_line(&snap);
        let view = cmdline_ui::cmdline_view(&line, caret, strip_cols(width, metrics.cell_w));
        draw_cmdline_row(cr, &metrics, &view, fg, &style);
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
        let budget = cmdline_ui::toast_budget_rows(available, self.metrics().cell_h);
        let view = cmdline_ui::toast_view(lines.len(), budget, self.toast_scroll.get());
        (lines, view)
    }

    /// Re-measures the toast against the CURRENT scroll offset and re-places the
    /// surface, without touching the per-wake bookkeeping in
    /// [`refresh_message_surfaces`].
    ///
    /// Its callers have different reasons: a render wake, where the message itself may have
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
    pub(super) fn refresh_message_surfaces(&self) {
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
        let budget = cmdline_ui::toast_budget_rows(available, self.metrics().cell_h);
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
        let metrics = self.metrics();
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
        let budget = cmdline_ui::toast_budget_rows(available, self.metrics().cell_h)
            .min(cmdline_ui::PUM_MAX_ROWS);
        let view = cmdline_ui::pum_view(snap.pum.items.len(), selected, budget);
        let cols = cmdline_ui::pum_width_cols(&snap.pum.items, view);
        (selected, view, cols)
    }

    /// Sizes and anchors the completion popup, or hides it.
    ///
    /// Three anchors. `Pum::grid == -1` anchors to the command line, whose `col` is a BYTE
    /// offset into the cmdline text — [`cmdline_ui::cmdline_columns`] converts it, the same
    /// call the caret makes, less the strip's scroll, [`cmdline_ui::cmdline_view`]'s
    /// `first`. A grid whose pane shows its edit-in-place page anchors to the box the page
    /// answers for the cell ([`Self::place_page_pum`]). Any other grid anchors to that pane's
    /// cell, which is [`crate::editor_inset::grid_rect`]'s rectangle (the centring offset, in
    /// the one place it lives) offset by the pane's own position inside the container.
    pub(super) fn place_pum(&self, snap: &Snapshot) {
        if !snap.pum.visible || snap.pum.items.is_empty() {
            self.clear_cell_anchor();
            self.pum_area.set_visible(false);
            return;
        }
        let metrics = self.metrics();
        let (_, view, cols) = self.pum_layout(snap);
        let w = (cols as f64).mul_add(metrics.cell_w, 2.0 * cmdline_ui::SURFACE_PADDING_PX);
        let h = (view.len as f64).mul_add(metrics.cell_h, 2.0 * cmdline_ui::SURFACE_PADDING_PX);
        self.pum_area.set_content_width(px(w));
        self.pum_area.set_content_height(px(h));
        if let Some(win) = self.page_pum_win(snap) {
            self.place_page_pum(snap, win, w);
            return;
        }
        self.clear_cell_anchor();

        let anchor = self.pum_anchor(snap, &metrics);
        let x = self.pum_x(anchor.0, w);
        self.pum_area.set_margin_start(px(x));
        match anchor.1 {
            // Anchored to the command line: the popup sits directly above the strip.
            None => {
                self.pum_area.set_valign(gtk::Align::End);
                self.pum_area.set_margin_top(0);
                self.pum_area
                    .set_margin_bottom(strip_height(metrics.cell_h));
            }
            // Anchored to a grid cell: Neovim's `row` is the completed word's own row, and the
            // popup's top edge is that row's top edge.
            Some(y) => {
                self.pum_area.set_valign(gtk::Align::Start);
                self.pum_area.set_margin_bottom(0);
                self.pum_area.set_margin_top(px(y.max(0.0)));
                if super::preview::active_range_log() {
                    self.log_menu(snap, anchor, None);
                }
            }
        }
        self.pum_area.set_visible(true);
    }

    /// The window of the pane whose grid the popup is anchored to, when that pane shows its
    /// edit-in-place page in a web view.
    fn page_pum_win(&self, snap: &Snapshot) -> Option<i64> {
        let grid = u64::try_from(snap.pum.grid).ok()?;
        let panes = self.panes.borrow();
        let pane = panes.values().find(|p| p.grid.get() == Some(grid))?;
        let kind = pane.page.borrow().as_ref().map(|page| page.kind);
        (kind == Some(PageKind::EditInPlace) && pane.web.borrow().is_some()).then_some(pane.win)
    }

    /// Places the popup, `w` wide, under the box window `win`'s page answers for its cell,
    /// asking the page when the cell changes, or hides it until an answer for the cell gives a
    /// box (`page_presentation::CellAnchor`).
    fn place_page_pum(&self, snap: &Snapshot, win: i64, w: f64) {
        let (row, col) = (snap.pum.row, snap.pum.col);
        let web = self
            .panes
            .borrow()
            .values()
            .find(|p| p.win == win)
            .and_then(|p| p.web.borrow().clone());
        let mut anchor = self.cell_anchor.get();
        let token = anchor.place(win, row, col);
        self.cell_anchor.set(anchor);
        if let (Some(token), Some(web)) = (token, &web) {
            self.ask_menu_cell(web, token, row, col);
        }
        let bounds = web
            .as_ref()
            .and_then(|web| web.compute_bounds(&self.container));
        let (Some(web), Some(cell), Some(bounds)) = (web, anchor.held(), bounds) else {
            self.pum_area.set_visible(false);
            return;
        };
        let (x, y) = page_presentation::menu_origin(cell, f64::from(web.height()));
        let x = self.pum_x(f64::from(bounds.x()) + x, w);
        let y = f64::from(bounds.y()) + y;
        self.pum_area.set_margin_start(px(x));
        self.pum_area.set_valign(gtk::Align::Start);
        self.pum_area.set_margin_bottom(0);
        self.pum_area.set_margin_top(px(y.max(0.0)));
        self.pum_area.set_visible(true);
        if super::preview::active_range_log() {
            let view = (
                f64::from(bounds.x()),
                f64::from(bounds.y()),
                f64::from(bounds.width()),
                f64::from(bounds.height()),
            );
            let native = self.pum_anchor(snap, &self.metrics());
            self.log_menu(snap, native, Some(view));
        }
    }

    /// The popup's left margin for an anchor at `x`: inside the container, for a popup `w` wide.
    fn pum_x(&self, x: f64, w: f64) -> f64 {
        let container_w = f64::from(self.container.width().max(0));
        match container_w {
            cw if cw > 0.0 => x.clamp(0.0, (cw - w).max(0.0)),
            _ => x.max(0.0),
        }
    }

    /// Anchors the popup to no page's cell.
    pub(super) fn clear_cell_anchor(&self) {
        let mut anchor = self.cell_anchor.get();
        anchor.clear();
        self.cell_anchor.set(anchor);
    }

    /// Writes the popup's menu log line (`page_presentation::menu_log_line`): `native` is what
    /// [`Self::pum_anchor`] answers for its cell and `view` the bounds of its page's view, `None`
    /// over a plain grid.
    fn log_menu(
        &self,
        snap: &Snapshot,
        native: (f64, Option<f64>),
        view: Option<(f64, f64, f64, f64)>,
    ) {
        let win = self
            .panes
            .borrow()
            .values()
            .find(|p| u64::try_from(snap.pum.grid).ok() == p.grid.get())
            .map_or(-1, |p| p.win);
        let page = view.and_then(|_| self.menu_page.borrow().clone());
        let line = page_presentation::menu_log_line(
            win,
            (snap.pum.row, snap.pum.col),
            (self.pum_area.margin_start(), self.pum_area.margin_top()),
            (native.0, native.1.unwrap_or(0.0)),
            view,
            page.as_deref(),
        );
        stderr_line!("{line}");
    }

    /// The popup's container-local `(x, Some(y))`, or `(x, None)` when it is anchored
    /// to the command line and belongs directly above the strip.
    fn pum_anchor(&self, snap: &Snapshot, metrics: &CellMetrics) -> (f64, Option<f64>) {
        if snap.pum.grid < 0 {
            let (line, prefix_len, caret) = cmdline_line(snap);
            let width = f64::from(self.cmdline_area.width());
            let first =
                cmdline_ui::cmdline_view(&line, caret, strip_cols(width, metrics.cell_w)).first;
            let byte = usize::try_from(snap.pum.col).unwrap_or(0);
            let (prefix, text) = line.split_at(prefix_len);
            let col = cmdline_ui::cmdline_columns(prefix, text, byte).saturating_sub(first);
            return (col as f64 * metrics.cell_w, None);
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

    /// Paints the message toast: an opaque band in `NormalFloat`'s background, else the
    /// editor's, with a low-contrast edge, carrying the visible slice of the message lines
    /// with each chunk in its own highlight over `NormalFloat` ([`Snapshot::toast_style`]).
    pub(super) fn draw_toast(&self, cr: &cairo::Context, width: f64, height: f64) {
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        let snap = core.read_snapshot();
        let metrics = self.metrics();
        let base = snap.toast_style(0);
        let fg = base.fg.unwrap_or(FALLBACK_FG);
        let bg = base.bg.unwrap_or(FALLBACK_BG);
        fill_surface(cr, width, height, fg, bg);

        let (lines, view) = self.toast_layout(&snap);
        let pad = cmdline_ui::SURFACE_PADDING_PX;
        for (i, line) in lines.iter().skip(view.first).take(view.len).enumerate() {
            let y = (i as f64).mul_add(metrics.cell_h, pad);
            let mut x = pad;
            for chunk in line {
                let style = snap.toast_style(chunk.attr_id);
                let chunk_fg = style.fg.unwrap_or(fg);
                let cells = draw_cells(cr, &metrics, x, y, &chunk.text, chunk_fg, &style);
                x += cells as f64 * metrics.cell_w;
            }
        }
    }

    /// Paints the completion popup: one row per visible item, the selected row drawn
    /// in reverse video so the selection reads without a theme ACCENT colour, which
    /// this front-end has no way to obtain — it resolves a light/dark preference
    /// ([`mod@crate::appearance`]) and takes no colour from the GTK theme at all.
    pub(super) fn draw_pum(&self, cr: &cairo::Context, width: f64, height: f64) {
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        let snap = core.read_snapshot();
        let metrics = self.metrics();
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
            draw_cells(cr, &metrics, pad, y, shown, text_fg, &base);
        }
    }

    /// Applies a scroll gesture on the toast, moving its window back through the older
    /// lines. Returns whether anything moved.
    ///
    /// The delta is routed through the same seam a pane's is: `mouse::scroll_threshold`
    /// picks the per-`gdk::ScrollUnit` threshold and a carried [`crate::mouse::ScrollAccumulator`]
    /// turns it into whole line steps, so a `ScrollUnit::Surface` device's many sub-line
    /// deltas park a carry instead of stepping a line per callback, and one flick moves
    /// as many lines as it earned. The accumulator is this surface's own rather than a
    /// [`crate::mouse::PaneScroll`]: the toast has no target grid, so the reset-on-grid-change rule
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
    pub(super) fn scroll_toast(&self, dy: f64, unit: gdk::ScrollUnit) -> bool {
        let threshold = mouse::scroll_threshold(unit, self.metrics().cell_h);
        let mut acc = self.toast_scroll_acc.get();
        let steps = acc.consume(dy, threshold);
        self.toast_scroll_acc.set(acc);
        if steps == 0 {
            return false;
        }
        let lines = self.toast_lines.get();
        let available = f64::from(self.pane_area.height().max(0));
        let budget = cmdline_ui::toast_budget_rows(available, self.metrics().cell_h);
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
}

/// Fills an overlay surface: its background `bg`, then a one-pixel edge.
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

/// The strip's whole line, the prompt and `firstc` and then the text, with the byte length of
/// the prompt and `firstc`, and the caret's column in the line.
///
/// One function, with [`strip_cols`], so the strip's paint and the popup's command-line anchor
/// scroll the same line alike.
fn cmdline_line(snap: &Snapshot) -> (String, usize, usize) {
    let prefix = format!("{}{}", snap.cmdline.prompt, snap.cmdline.firstc);
    let text = snap.cmdline.text();
    let caret = cmdline_ui::cmdline_columns(&prefix, &text, snap.cmdline.pos);
    (format!("{prefix}{text}"), prefix.len(), caret)
}

/// The whole cells across a strip `width` pixels wide, or none when that is not finite and
/// positive.
fn strip_cols(width: f64, cell_w: f64) -> usize {
    let cols = (width / cell_w).floor();
    if cols.is_finite() && cols > 0.0 {
        cols as usize
    } else {
        0
    }
}

/// Computes the cmdline strip's pixel height from the cell height.
pub(super) fn strip_height(cell_h: f64) -> i32 {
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

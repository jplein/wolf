//! A pane's paint: what its draw reads, taken under one snapshot read that no paint holds; the
//! sample of that read a render wake compares to decide whether the pane redraws; and the draw.
//!
//! A wake redraws a pane only when its sample differs from the one its last draw recorded
//! ([`pane_damage::panes_to_redraw`]). The draw records it rather than the wake, because a frame
//! can paint a flush newer than the wake that queued it, which would otherwise redraw again.

use std::collections::BTreeMap;
use std::sync::Arc;

use adw::prelude::*;

use wolf_core::{
    CoreApi, CursorShape, GridFrame, HighlightTable, PaneStatus, Rgb, ScrollRows, TerminalFrame,
};

use crate::cursor;
use crate::editor_inset::GridRect;
use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::grid_canvas::GridCanvas;
use crate::layout::PaneId;
use crate::pane_damage;
use crate::render::{draw_glyph, draw_text_line, set_source, FALLBACK_BG, FALLBACK_FG};
use crate::scrollbar::{self, ScrollbarGeometry};
use crate::statusbar_layout::{self, StatusbarText};
use crate::terminal::canvas::TerminalCanvas;
use crate::CellMetrics;

use super::PaneInner;

/// What one pane's draw reads, which a wake compares with the sample of the pane's last draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PaneSample {
    /// The editor's default foreground and background, which the fill and the strip take.
    colors: (Rgb, Rgb),
    /// The strip's lines.
    status: PaneStatus,
    /// Whether the strip paints at full strength.
    active: bool,
    /// Whether the grid rectangle is uncapped.
    full_width: bool,
    /// What paints below the strip.
    body: PaneBody,
}

/// What a pane paints below its strip, as its sample holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PaneBody {
    /// A page, a preview's or an edit-in-place pane's, whose web view covers the grid.
    Page,
    /// A session's frame by its version, and whether its cursor takes the frame's style.
    Terminal { version: u64, focused: bool },
    /// A grid frame by its id and stamp, its window's scrollbar rows, and the cursor when it is
    /// on that grid.
    Grid {
        grid: u64,
        stamp: u64,
        rows: Option<ScrollRows>,
        cursor: Option<CursorMark>,
    },
    /// No frame to paint.
    Empty,
}

/// The cursor as a pane paints it: its cell, its shape and its colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CursorMark {
    row: usize,
    col: usize,
    shape: CursorShape,
    cell_percentage: Option<u32>,
    fill: Rgb,
    glyph: Rgb,
}

/// The frames a grid body paints, read by `Arc`.
struct GridPaint {
    frame: Arc<GridFrame>,
    /// What the frame's cells resolve against.
    highlights: HighlightTable,
    /// The scrollbar's rows, for a pane bound to its grid.
    rows: Option<ScrollRows>,
}

/// What one pane's draw paints: its sample, and the frames it reads by `Arc`.
pub(super) struct PanePaint {
    /// What the wake compares and the draw records.
    pub(super) sample: PaneSample,
    /// The grid frame of a grid body.
    grid: Option<GridPaint>,
    /// The session frame of a terminal body.
    terminal: Option<Arc<TerminalFrame>>,
}

impl PaneInner {
    /// Reads what pane `pane_id`'s draw paints: its cached state, then its session's frame, then
    /// under one snapshot read its grid frame and highlights by `Arc` and the rest by copy. The
    /// guard drops before this returns, so no paint holds it.
    ///
    /// It takes whatever grid the pane is bound to without looking at its buffer type, so a
    /// scripted Neovim terminal's grid paints as an editor grid does.
    pub(super) fn read_pane(&self, core: &dyn CoreApi, pane_id: PaneId) -> PanePaint {
        // One borrow, one statement: paint rect, click rect, strip and grid agree within a frame.
        let (win, grid_id, status, full_width, hosts_page, session) = {
            let panes = self.panes.borrow();
            panes.get(&pane_id).map_or_else(
                || {
                    (
                        0,
                        None,
                        wolf_core::pane_status("", None, None),
                        false,
                        false,
                        None,
                    )
                },
                |p| {
                    (
                        p.win,
                        p.grid.get(),
                        p.status.borrow().clone(),
                        p.full_width.get(),
                        p.page.borrow().is_some(),
                        p.terminal.get(),
                    )
                },
            )
        };
        let active = self.active_pane() == Some(pane_id);
        // Read before the snapshot guard below, so the session's frame lock never nests in it.
        let terminal = session.and_then(|session| core.terminal_frame(session));
        let snap = core.read_snapshot();
        let style = snap.highlights.resolve(0);
        let colors = (
            style.fg.unwrap_or(FALLBACK_FG),
            style.bg.unwrap_or(FALLBACK_BG),
        );
        let mut grid = None;
        let body = if let Some(frame) = &terminal {
            let focused = self.tab_focused.get() && active;
            PaneBody::Terminal {
                version: frame.version,
                focused,
            }
        } else if hosts_page {
            PaneBody::Page
        } else {
            // An unbound pane, or one whose grid is gone, paints the active grid.
            let id = grid_id
                .filter(|g| snap.grids.contains_key(g))
                .unwrap_or_else(|| snap.active_grid_id());
            match snap.grids.get(&id) {
                Some(frame) => {
                    // A thumb only for a pane whose own grid this is, from its window's rows.
                    let rows = grid_id
                        .filter(|g| *g == id)
                        .and(snap.scroll_rows.get(&win).copied());
                    let mode = snap.mode_infos.get(snap.cursor.mode_idx);
                    let (fill, glyph) = cursor::cursor_colors(&snap);
                    let mark = CursorMark {
                        row: snap.cursor.row,
                        col: snap.cursor.col,
                        shape: mode.map_or(CursorShape::Block, |m| m.shape),
                        cell_percentage: mode.and_then(|m| m.cell_percentage),
                        fill,
                        glyph,
                    };
                    grid = Some(GridPaint {
                        frame: Arc::clone(frame),
                        highlights: snap.highlights.clone(),
                        rows,
                    });
                    PaneBody::Grid {
                        grid: id,
                        stamp: frame.stamp,
                        rows,
                        cursor: pane_damage::cursor_mark(grid_id, snap.cursor.grid, mark),
                    }
                }
                None => PaneBody::Empty,
            }
        };
        drop(snap);
        PanePaint {
            sample: PaneSample {
                colors,
                status,
                active,
                full_width,
                body,
            },
            grid,
            terminal,
        }
    }

    /// Queues a redraw of each pane whose sample differs from the one its last draw recorded,
    /// the drawer's included. With `terminals_only` it samples only the terminal panes and
    /// queues no strip; otherwise it also queues the strips, which redraw on every full pass.
    pub(super) fn queue_damaged(&self, terminals_only: bool) {
        let ids: Vec<PaneId> = self
            .panes
            .borrow()
            .iter()
            .filter(|(_, p)| !terminals_only || p.terminal.get().is_some())
            .map(|(&id, _)| id)
            .collect();
        let current: BTreeMap<PaneId, PaneSample> = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            ids.into_iter()
                .map(|id| (id, self.read_pane(&**core, id).sample))
                .collect()
        };
        let panes = self.panes.borrow();
        let painted: BTreeMap<PaneId, PaneSample> = panes
            .iter()
            .filter_map(|(&id, p)| p.painted.borrow().clone().map(|sample| (id, sample)))
            .collect();
        for id in pane_damage::panes_to_redraw(&painted, &current) {
            if let Some(p) = panes.get(&id) {
                p.area.queue_draw();
            }
        }
        drop(panes);
        if terminals_only {
            return;
        }
        self.cmdline_area.queue_draw();
        self.toast_area.queue_draw();
        self.pum_area.queue_draw();
    }

    /// Queues a redraw of every pane area and of the strips, whatever their samples. For a
    /// change no wake samples after: a rebuilt pane area, a zoom, a tab's focus.
    pub(super) fn queue_redraw(&self) {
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

    /// Paints the whole of pane `pane_id` from [`Self::read_pane`]: the editor background across
    /// the entire allocation, the statusbar strip's two lines of text, then its grid through its
    /// [`GridCanvas`] plus the cursor iff this pane owns the cursor's grid. It records the sample
    /// it paints for [`Self::queue_damaged`].
    ///
    /// The strip, the padding and the grid are all painted here rather than being
    /// separate widgets, and the background fill is why: the padding must be the
    /// EDITOR's background, a per-frame value out of the snapshot, whereas a GTK
    /// widget's background is theme-owned. See `notes/wolf-gnome/window-structure.md`.
    ///
    /// **`WolfCore::pane_status` must never be called from here**, and neither may
    /// `display_path` or `preview_body`. The strings come out of the per-pane cache
    /// [`Self::refresh_pane_state`] fills on the wake, which the sample holds: a value read here
    /// is one the wake's redraw decision never sees.
    ///
    /// **The grid clip is required, not decorative.** The resize round trip is
    /// asynchronous — GTK allocates, we call `resize_grid`, Neovim answers on a
    /// later flush — so the grid frame can transiently be LARGER than the current
    /// allocation. Without the clip those extra rows paint into this pane's bottom
    /// padding and under the neighbouring pane's strip: the widget bounds are wider
    /// than the grid rectangle, so they do not bound the overflow.
    ///
    /// A terminal pane paints its session's frame through its [`TerminalCanvas`] into the
    /// grid rectangle, in place of the placeholder's grid and the Neovim cursor, with the
    /// thumb from the session's scrollbar. Its cursor takes the frame's style only in the
    /// active pane of a focused tab, and is hollow elsewhere.
    ///
    /// The thumb's opacity is the fade's ([`Self::scrollbar_alpha`]), which no sample holds: no
    /// wake moves it, and a hover, a scroll or the fade queues the panes' redraws itself.
    ///
    /// The strip's clip bounds a long path to its own pane, and draws no ellipsis:
    /// ellipsizing needs a second Pango layout builder in the widget layer, which is
    /// exactly what `render.rs`'s one-glyph-path rule exists to prevent.
    pub(super) fn draw_pane(
        &self,
        cr: &cairo::Context,
        pane_id: PaneId,
        size: (f64, f64),
        scale: f64,
    ) {
        // Top level of the draw family, not inside `wake`: GTK draws from the frame clock after the
        // wake handler returns (`frame_stats`'s module docs).
        let _guard = frame_metrics::scope(Bucket::DrawPane);
        let (width, height) = size;
        let paint = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            let read_start = frame_metrics::begin();
            let paint = self.read_pane(&**core, pane_id);
            frame_metrics::end(Bucket::DrawRead, read_start);
            paint
        };
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            *p.painted.borrow_mut() = Some(paint.sample.clone());
        }
        let PaneSample {
            colors: (fg, bg),
            status,
            active,
            full_width,
            body,
        } = &paint.sample;
        let (fg, bg) = (*fg, *bg);

        // The WHOLE allocation, so the strip band and all four padding gutters are
        // the editor's background rather than an unpainted or theme-coloured frame.
        set_source(cr, bg);
        cr.rectangle(0.0, 0.0, width, height);
        cr.fill().expect("cairo pane background fill failed");

        let rect = self.pane_grid_rect_for(width, height, self.pane_cap(*full_width));
        let text = statusbar_layout::statusbar_text(fg, bg, *active);

        // The whole strip. Recorded for a PREVIEW pane too, which
        // is why `count(draw.status) >= count(draw.grid)`.
        let status_start = frame_metrics::begin();
        // `rect.x` and not a separate inset: the strip's text and the grid's text
        // share ONE origin by construction (see `editor_inset`'s module docs).
        self.draw_strip(cr, width, rect.x, status, text);
        frame_metrics::end(Bucket::DrawStatus, status_start);

        if let Some(frame) = paint.terminal.as_deref() {
            // The session's cells replace the placeholder's grid and the Neovim cursor.
            let focused = matches!(body, PaneBody::Terminal { focused: true, .. });
            if let Some(p) = self.panes.borrow().get(&pane_id) {
                let mut canvas = p.canvas.borrow_mut();
                let canvas = canvas.get_or_insert_with(TerminalCanvas::new);
                canvas.update(cr, frame, &self.metrics, scale);
                canvas.paint(cr, rect, frame, &self.metrics, focused);
            }
            let rows = scrollbar::terminal_rows(frame.scrollbar);
            if let Some(bar) = ScrollbarGeometry::new(width, rect, rows) {
                fill_thumb(cr, bar.thumb, bg, self.scrollbar_alpha());
            }
            return;
        }

        // A page skips exactly the grid, its cursor and the thumb; background and strip paint as for an
        // editor. The web view scrolls itself. See notes/wolf-gnome/window-structure.md
        let (PaneBody::Grid { grid, cursor, .. }, Some(grid_paint)) = (body, &paint.grid) else {
            return;
        };
        cr.save().expect("cairo save failed before the grid");
        cr.rectangle(rect.x, rect.y, rect.w, rect.h);
        cr.clip();
        // The canvas's repaint and blit alone, never recorded for a page or a terminal pane.
        let grid_start = frame_metrics::begin();
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            let mut canvas = p.grid_canvas.borrow_mut();
            let canvas = canvas.get_or_insert_with(GridCanvas::new);
            canvas.update(
                cr,
                *grid,
                &grid_paint.frame,
                &grid_paint.highlights,
                &self.metrics,
                scale,
            );
            canvas.paint(cr, rect.x, rect.y);
        }
        frame_metrics::end(Bucket::DrawGrid, grid_start);
        if let Some(mark) = cursor {
            // The canvas's whole-pixel origin, so the cursor lands on its cell.
            cr.translate(rect.x.round(), rect.y.round());
            draw_cursor(
                cr,
                mark,
                &grid_paint.frame,
                &grid_paint.highlights,
                &self.metrics,
            );
        }
        cr.restore().expect("cairo restore failed after the grid");

        // Outside the grid clip: the thumb lives in the right padding gutter.
        if let Some(bar) = grid_paint
            .rows
            .and_then(|rows| ScrollbarGeometry::new(width, rect, rows))
        {
            fill_thumb(cr, bar.thumb, bg, self.scrollbar_alpha());
        }
    }

    /// Paints pane `pane_id`'s title strip as [`Self::draw_pane`] paints it, the editor
    /// background included, along the top of `cr`, for a pane drag's ghost; nothing while the
    /// pane has no widgets or no core is live.
    pub(super) fn draw_strip_copy(&self, cr: &cairo::Context, pane_id: PaneId) {
        let Some((width, height)) = self
            .panes
            .borrow()
            .get(&pane_id)
            .map(|p| (f64::from(p.area.width()), f64::from(p.area.height())))
        else {
            return;
        };
        let sample = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            self.read_pane(&**core, pane_id).sample
        };
        let (fg, bg) = sample.colors;
        set_source(cr, bg);
        cr.rectangle(0.0, 0.0, width, self.statusbar.height);
        cr.fill().expect("cairo strip copy fill failed");
        let rect = self.pane_grid_rect_for(width, height, self.pane_cap(sample.full_width));
        let text = statusbar_layout::statusbar_text(fg, bg, sample.active);
        self.draw_strip(cr, width, rect.x, &sample.status, text);
    }

    /// Draws a pane's statusbar strip, `width` wide along the top of `cr` and clipped to it:
    /// `status`'s lines in `text`'s colours and weight, from `text_x`, the grid's text origin.
    fn draw_strip(
        &self,
        cr: &cairo::Context,
        width: f64,
        text_x: f64,
        status: &PaneStatus,
        text: StatusbarText,
    ) {
        cr.save().expect("cairo save failed before the statusbar");
        cr.rectangle(0.0, 0.0, width, self.statusbar.height);
        cr.clip();
        let primary_font = if text.primary_bold {
            &self.statusbar_primary_bold
        } else {
            &self.statusbar_primary
        };
        draw_text_line(
            cr,
            primary_font,
            text_x,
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
                text_x,
                self.statusbar.secondary_line_top,
                &status.display_path,
                text.secondary,
            );
        }
        cr.restore()
            .expect("cairo restore failed after the statusbar");
    }
}

/// Draws the cursor `mark` over `frame`'s cells: the shape follows the mode's
/// [`CursorShape`], the fill is opaque and contrasting ([`cursor::cursor_colors`]), and a
/// block cursor redraws the glyph under it in the mark's glyph colour.
fn draw_cursor(
    cr: &cairo::Context,
    mark: &CursorMark,
    frame: &GridFrame,
    highlights: &HighlightTable,
    metrics: &CellMetrics,
) {
    let cell_x = mark.col as f64 * metrics.cell_w;
    let cell_y = mark.row as f64 * metrics.cell_h;
    let (x, y, w, h) = cursor::cursor_rect(
        mark.shape,
        cell_x,
        cell_y,
        metrics.cell_w,
        metrics.cell_h,
        mark.cell_percentage,
    );
    set_source(cr, mark.fill);
    cr.rectangle(x, y, w, h);
    cr.fill().expect("cairo cursor fill failed");

    if mark.shape == CursorShape::Block {
        if let Some(cell) = frame.cell(mark.row, mark.col) {
            if !cell.text.is_empty() {
                let style = highlights.resolve(cell.hl_id);
                draw_glyph(cr, metrics, cell_x, cell_y, &cell.text, mark.glyph, &style);
            }
        }
    }
}

/// Fills the scrollbar thumb in its colour over the editor background `bg`, the bar at opacity
/// `alpha`; nothing while the bar is hidden.
fn fill_thumb(cr: &cairo::Context, thumb: GridRect, bg: Rgb, alpha: f64) {
    if alpha <= 0.0 {
        return;
    }
    set_source(cr, scrollbar::scrollbar_thumb_color(bg, alpha));
    cr.rectangle(thumb.x, thumb.y, thumb.w, thumb.h);
    cr.fill().expect("cairo scrollbar thumb fill failed");
}

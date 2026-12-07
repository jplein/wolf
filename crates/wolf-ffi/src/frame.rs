//! The methods of the grid frames [`FfiFrame`], [`FfiGridFrame`] and [`FfiGridRow`] and of
//! [`FfiCell`], and the helpers that pack their colours and cursor.

use std::sync::Arc;

use crate::discriminants::{cursor_shape, packed_color};
use crate::{
    clamp_u16, clamp_u32, guarded, pack_flags, FfiCell, FfiColor, FfiFrame, FfiGridCursor,
    FfiGridFrame, FfiGridRow, GridCursor,
};
use wolf_core::{CursorShape, Grid, ResolvedStyle, Rgb};

impl FfiCell {
    /// The cell's text (one grapheme cluster), empty for a placeholder cell.
    #[must_use]
    pub fn text(&self) -> String {
        guarded(None, String::new(), || self.text.clone())
    }

    /// The resolved foreground color.
    #[must_use]
    pub fn fg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.fg))
    }

    /// The resolved background color.
    #[must_use]
    pub fn bg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.bg))
    }

    /// The resolved special (underline) color.
    #[must_use]
    pub fn special(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.special))
    }

    /// The packed style flags (bold/italic/underline/undercurl/strikethrough).
    #[must_use]
    pub fn flags(&self) -> u8 {
        guarded(None, 0, || self.flags)
    }
}

impl FfiGridFrame {
    /// Takes grid `grid` and the highlight table out of `snapshot`, sharing both, and the cursor
    /// when it is on `grid`; the empty frame for an absent grid. Public so the headless
    /// `tests/frame_pack.rs` can drive it.
    #[must_use]
    pub fn from_snapshot(snapshot: &wolf_core::Snapshot, grid: u64) -> Self {
        let frame = snapshot.grids.get(&grid).map(Arc::clone);
        let cursor = frame
            .as_deref()
            .filter(|_| snapshot.cursor.grid == grid)
            .map(|frame| grid_cursor(snapshot, frame));
        Self {
            frame,
            highlights: snapshot.highlights.clone(),
            cursor,
        }
    }

    /// The `seq` of the flush at which anything in the grid last changed.
    #[must_use]
    pub fn stamp(&self) -> u64 {
        guarded(None, 0, || {
            self.frame.as_ref().map_or(0, |frame| frame.stamp)
        })
    }

    /// The width in cells.
    #[must_use]
    pub fn cols(&self) -> u16 {
        guarded(None, 0, || {
            self.frame.as_ref().map_or(0, |frame| clamp_u16(frame.cols))
        })
    }

    /// The height in cells.
    #[must_use]
    pub fn rows(&self) -> u16 {
        guarded(None, 0, || {
            self.frame.as_ref().map_or(0, |frame| clamp_u16(frame.rows))
        })
    }

    /// The `seq` of the flush at which row `row` last changed; `0` for a row the frame has no
    /// version for, as in a frame built by hand.
    #[must_use]
    pub fn row_version(&self, row: u16) -> u64 {
        guarded(None, 0, || {
            self.frame
                .as_ref()
                .and_then(|frame| frame.row_versions.get(usize::from(row)).copied())
                .unwrap_or(0)
        })
    }

    /// Row `row`'s cells, resolved once against the frame's highlight table.
    #[must_use]
    pub fn row(&self, row: u16) -> FfiGridRow {
        guarded(None, FfiGridRow::default(), || {
            let mut out = FfiGridRow::default();
            let Some(frame) = self.frame.as_deref() else {
                return out;
            };
            for col in 0..frame.cols {
                let Some(cell) = frame.cell(usize::from(row), col) else {
                    break;
                };
                let style = self.highlights.resolve(cell.hl_id);
                out.text.push_str(&cell.text);
                out.text_ends.push(clamp_u32(out.text.len()));
                out.fg.push(pack_color(style.fg));
                out.bg.push(pack_color(style.bg));
                out.special.push(pack_color(style.special));
                out.flags.push(pack_flags(&style));
            }
            out
        })
    }

    /// The cursor as the snapshot the frame was taken from held it, all `0` and not visible
    /// unless it was on this frame's grid.
    #[must_use]
    pub fn cursor(&self) -> FfiGridCursor {
        guarded(None, FfiGridCursor::empty(), || {
            let cursor = self.cursor.unwrap_or_default();
            FfiGridCursor {
                visible: self.cursor.is_some(),
                row: cursor.row,
                col: cursor.col,
                shape: cursor.shape,
                cell_percentage: cursor.cell_percentage,
                fill: cursor.fill,
                glyph: cursor.glyph,
            }
        })
    }
}

impl FfiGridRow {
    /// The cells' text joined, left to right; an empty cell adds nothing.
    #[must_use]
    pub fn text(&self) -> String {
        guarded(None, String::new(), || self.text.clone())
    }

    /// Each cell's end byte offset in [`text`](Self::text); a cell starts where the previous
    /// one ends.
    #[must_use]
    pub fn text_ends(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.text_ends.clone())
    }

    /// Each cell's resolved foreground, packed per [`packed_color`].
    #[must_use]
    pub fn fg(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.fg.clone())
    }

    /// Each cell's resolved background, packed per [`packed_color`].
    #[must_use]
    pub fn bg(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.bg.clone())
    }

    /// Each cell's resolved special (underline) colour, packed per [`packed_color`].
    #[must_use]
    pub fn special(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.special.clone())
    }

    /// Each cell's [`flag`](crate::discriminants::flag) bits.
    #[must_use]
    pub fn flags(&self) -> Vec<u8> {
        guarded(None, Vec::new(), || self.flags.clone())
    }
}

impl FfiFrame {
    /// Grid width in columns.
    #[must_use]
    pub fn cols(&self) -> u16 {
        guarded(None, 0, || self.cols)
    }

    /// Grid height in rows.
    #[must_use]
    pub fn rows(&self) -> u16 {
        guarded(None, 0, || self.rows)
    }

    /// Cursor row (grid coordinate).
    #[must_use]
    pub fn cursor_row(&self) -> u16 {
        guarded(None, 0, || self.cursor_row)
    }

    /// Cursor column (grid coordinate).
    #[must_use]
    pub fn cursor_col(&self) -> u16 {
        guarded(None, 0, || self.cursor_col)
    }

    /// Cursor shape (0 = Block, 1 = Horizontal, 2 = Vertical).
    #[must_use]
    pub fn cursor_shape(&self) -> u8 {
        guarded(None, cursor_shape::BLOCK, || self.cursor_shape)
    }

    /// Bar-cursor cell coverage percentage (1–100), or 0 if unspecified.
    #[must_use]
    pub fn cursor_cell_percentage(&self) -> u32 {
        guarded(None, 0, || self.cursor_cell_percentage)
    }

    /// Whether the cursor lives on THIS frame's grid (so it should be drawn here).
    #[must_use]
    pub fn cursor_visible(&self) -> bool {
        guarded(None, false, || self.cursor_visible)
    }

    /// The grid id this frame was packed from.
    #[must_use]
    pub fn grid_id(&self) -> u64 {
        guarded(None, 0, || self.grid_id)
    }

    /// The grid id the cursor currently lives on (at pack time), so a pane can
    /// tell whether the cursor belongs to it even when it is not this frame's grid.
    #[must_use]
    pub fn cursor_grid(&self) -> u64 {
        guarded(None, 0, || self.cursor_grid)
    }

    /// The editor default foreground color.
    #[must_use]
    pub fn default_fg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || self.default_fg.dup())
    }

    /// The editor default background color.
    #[must_use]
    pub fn default_bg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || self.default_bg.dup())
    }

    /// The cursor fill color (reverse-video; ported from wolf-gnome's `cursor.rs`).
    #[must_use]
    pub fn cursor_fill(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || self.cursor_fill.dup())
    }

    /// The cursor glyph color (the readable color over the fill).
    #[must_use]
    pub fn cursor_glyph(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || self.cursor_glyph.dup())
    }

    /// The flat, row-major grid of resolved cells (`cols * rows` entries).
    #[must_use]
    pub fn cells(&self) -> Vec<FfiCell> {
        guarded(None, Vec::new(), || self.cells.clone())
    }

    /// The viewport's first visible buffer line (0-based, as nvim's
    /// `win_viewport` reports; botline is one-past-last-visible), or 0 when this
    /// grid has no associated window.
    #[must_use]
    pub fn topline(&self) -> u64 {
        guarded(None, 0, || self.topline)
    }

    /// One past the viewport's last visible buffer line, or 0 when no window.
    #[must_use]
    pub fn botline(&self) -> u64 {
        guarded(None, 0, || self.botline)
    }

    /// The cursor's buffer line, or 0 when no window.
    #[must_use]
    pub fn curline(&self) -> u64 {
        guarded(None, 0, || self.curline)
    }

    /// The buffer's total line count, or 0 when no window.
    #[must_use]
    pub fn linecount(&self) -> u64 {
        guarded(None, 0, || self.linecount)
    }

    /// An empty `0x0` frame (used when the core has already been shut down).
    pub(crate) fn empty() -> Self {
        Self {
            cols: 0,
            rows: 0,
            cursor_row: 0,
            cursor_col: 0,
            cursor_shape: cursor_shape::BLOCK,
            cursor_cell_percentage: 0,
            cursor_visible: false,
            grid_id: 0,
            cursor_grid: 0,
            default_fg: FfiColor::unset(),
            default_bg: FfiColor::unset(),
            cursor_fill: FfiColor::unset(),
            cursor_glyph: FfiColor::unset(),
            cells: Vec::new(),
            topline: 0,
            botline: 0,
            curline: 0,
            linecount: 0,
        }
    }

    /// Builds a frame from a render-state snapshot's ACTIVE grid, resolving its
    /// cells against the highlight table in Rust.
    ///
    /// Delegates to [`FfiFrame::from_snapshot_grid`] with the snapshot's active
    /// grid id. Public so the headless `tests/frame_pack.rs` integration test can
    /// drive the snapshot-level packing directly (no live `WolfCore`); `read_frame`
    /// keeps delegating to it.
    #[must_use]
    pub fn from_snapshot(snapshot: &wolf_core::Snapshot) -> Self {
        Self::from_snapshot_grid(snapshot, snapshot.active_grid_id())
    }

    /// Builds a frame from a SPECIFIC `grid_id` of a render-state snapshot,
    /// resolving that grid's cells against the highlight table in Rust.
    ///
    /// An absent grid yields `FfiFrame::empty` (`cols()`/`rows()` 0). `cursor_visible` is per-grid
    /// (`snapshot.cursor.grid == grid_id`), and the cursor reverse-video colors are
    /// computed against the REQUESTED grid's cell under the cursor (irrelevant when
    /// the cursor is not on this grid).
    #[must_use]
    pub fn from_snapshot_grid(snapshot: &wolf_core::Snapshot, grid_id: u64) -> Self {
        let Some(grid) = snapshot.grid(grid_id) else {
            return Self::empty();
        };
        let highlights = &snapshot.highlights;

        let mut cells = Vec::with_capacity(grid.cols * grid.rows);
        for row in 0..grid.rows {
            for col in 0..grid.cols {
                let (text, style) = match grid.cell(row, col) {
                    Some(cell) => (cell.text.clone(), highlights.resolve(cell.hl_id)),
                    None => (String::new(), ResolvedStyle::default()),
                };
                cells.push(FfiCell {
                    text,
                    fg: style.fg,
                    bg: style.bg,
                    special: style.special,
                    flags: pack_flags(&style),
                });
            }
        }

        let (shape, cell_percentage) = cursor_mode(snapshot);

        let (fill, glyph) = cursor_colors(snapshot, grid);

        let vp = snapshot
            .windows
            .get(&grid_id)
            .map(|w| w.viewport)
            .unwrap_or_default();

        Self {
            cols: clamp_u16(grid.cols),
            rows: clamp_u16(grid.rows),
            cursor_row: clamp_u16(snapshot.cursor.row),
            cursor_col: clamp_u16(snapshot.cursor.col),
            cursor_shape: pack_cursor_shape(shape),
            cursor_cell_percentage: cell_percentage.unwrap_or(0),
            cursor_visible: snapshot.cursor.grid == grid_id,
            grid_id,
            cursor_grid: snapshot.cursor.grid,
            default_fg: FfiColor::from_opt(highlights.defaults.fg),
            default_bg: FfiColor::from_opt(highlights.defaults.bg),
            cursor_fill: FfiColor::from_rgb(fill),
            cursor_glyph: FfiColor::from_rgb(glyph),
            cells,
            topline: vp.topline,
            botline: vp.botline,
            curline: vp.curline,
            linecount: vp.linecount,
        }
    }
}

/// Fallback foreground (white) when neither a highlight nor the defaults set one,
/// mirroring wolf-gnome's `render::FALLBACK_FG`.
const FALLBACK_FG: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};

/// Fallback background (black), mirroring wolf-gnome's `render::FALLBACK_BG`.
const FALLBACK_BG: Rgb = Rgb { r: 0, g: 0, b: 0 };

/// Packs an `Option<Rgb>` into an [`FfiGridRow`] colour: `0x00RRGGBB` with
/// [`packed_color::SET`], or `0` when unset.
fn pack_color(c: Option<Rgb>) -> u32 {
    c.map_or(0, |c| packed_color::SET | FfiColor::from_rgb(c).rgb)
}

/// The cursor shape and cell percentage of `snapshot`'s current mode; the default shape and no
/// percentage for a mode `mode_info_set` has not described.
fn cursor_mode(snapshot: &wolf_core::Snapshot) -> (CursorShape, Option<u32>) {
    snapshot
        .mode_infos
        .get(snapshot.cursor.mode_idx)
        .map_or((CursorShape::default(), None), |m| {
            (m.shape, m.cell_percentage)
        })
}

/// The cursor of `snapshot` as a frame of `grid` holds it, in the shape and colours
/// [`FfiFrame::from_snapshot_grid`] packs.
fn grid_cursor(snapshot: &wolf_core::Snapshot, grid: &Grid) -> GridCursor {
    let (shape, cell_percentage) = cursor_mode(snapshot);
    let (fill, glyph) = cursor_colors(snapshot, grid);
    GridCursor {
        row: clamp_u16(snapshot.cursor.row),
        col: clamp_u16(snapshot.cursor.col),
        shape: pack_cursor_shape(shape),
        cell_percentage: cell_percentage.unwrap_or(0),
        fill: pack_color(Some(fill)),
        glyph: pack_color(Some(glyph)),
    }
}

/// Packs a [`CursorShape`] into its `u8` discriminant.
fn pack_cursor_shape(shape: CursorShape) -> u8 {
    match shape {
        CursorShape::Block => cursor_shape::BLOCK,
        CursorShape::Horizontal => cursor_shape::HORIZONTAL,
        CursorShape::Vertical => cursor_shape::VERTICAL,
    }
}

/// Computes the cursor's `(fill, glyph)` colors (reverse video, honoring the
/// `WolfCursor` app-theme group first, then a visible mode cursor highlight),
/// ported from — and kept in lockstep with — wolf-gnome's
/// `cursor::cursor_colors`.
///
/// The `WolfCursor` theme group (`Snapshot.theme.cursor`) is honored FIRST and
/// unconditionally (an explicit app-level opt-in): a set `theme.cursor.bg`
/// becomes the fill, with the glyph from `theme.cursor.fg` or — when unset —
/// the underlying cell's background (the reverse-video glyph).
///
/// Reads the cell under the cursor from `grid` (the REQUESTED grid being packed),
/// not the active grid, so a per-pane frame computes the cursor colors against its
/// own grid (irrelevant when the cursor is not on that grid).
fn cursor_colors(snap: &wolf_core::Snapshot, grid: &Grid) -> (Rgb, Rgb) {
    let defaults = &snap.highlights.defaults;

    let (cell_fg, cell_bg) = match grid.cell(snap.cursor.row, snap.cursor.col) {
        Some(cell) => {
            let style = snap.highlights.resolve(cell.hl_id);
            (
                style.fg.unwrap_or(FALLBACK_FG),
                style.bg.unwrap_or(FALLBACK_BG),
            )
        }
        None => (
            defaults.fg.unwrap_or(FALLBACK_FG),
            defaults.bg.unwrap_or(FALLBACK_BG),
        ),
    };

    // The WolfCursor theme override wins unconditionally (explicit opt-in, unlike the guarded
    // mode-attr path below); a bg-only group keeps the reverse-video glyph (the cell's bg).
    if let Some(bg) = snap.theme.cursor.bg {
        return (bg, snap.theme.cursor.fg.unwrap_or(cell_bg));
    }

    if let Some(attr_id) = snap
        .mode_infos
        .get(snap.cursor.mode_idx)
        .and_then(|mode| mode.attr_id)
    {
        let style = snap.highlights.resolve(attr_id);
        if let (Some(f), Some(b)) = (style.fg, style.bg) {
            if b != cell_bg && b != f {
                return (b, f);
            }
        }
    }

    (cell_fg, cell_bg)
}

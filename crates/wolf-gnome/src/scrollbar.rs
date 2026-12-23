//! The pure rules of a pane's scrollbar: its track, thumb and strip projected from a window's
//! rows, what a press on it and a drag of its thumb ask for, and how opaque it is.
//!
//! No cairo, no pango, no widget: the whole rulebook is a function of values, so it
//! runs in the fast unit suite the way [`crate::editor_inset`] and
//! [`crate::statusbar_layout`] do. `pane_view::draw_pane` fills the thumb this module
//! places, and `pane_view`'s scrollbar glue carries out its presses, drags and fade.
//!
//! ## The scrollbar is a control
//!
//! A press on a bar and a drag of its thumb ask Neovim or a terminal session to scroll, as
//! `specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll` has
//! it. An editor pane's bar is measured in its window's `Snapshot::scroll_rows` entry, and a
//! terminal pane's in its frame's scrollbar, through [`terminal_rows`].
//!
//! The bar is painted, and there is no `gtk::Scrollbar`. The gutter it sits in is painted in
//! the editor's own background, a per-frame value out of the snapshot, while a widget's
//! background is theme-owned — the same reason the statusbar strip is painted, per
//! `notes/wolf-gnome/window-structure.md`. And a widget child would ride the pane's host
//! `gtk::Overlay`, re-parented into a freshly rebuilt tree on every layout change, inside the
//! pane area `notes/wolf-gnome/window-structure.md`'s focus regime warns about.
//!
//! ## The bar sits in the pane's right PADDING GUTTER
//!
//! [`ScrollbarGeometry::new`] measures the track from the PANE's right edge, not from the grid
//! rectangle's: measured from the grid rectangle, the bar would overlap the last
//! text column in any pane narrower than the column cap. With
//! [`SCROLLBAR_THICKNESS_PX`] plus [`SCROLLBAR_MARGIN_PX`] no wider than
//! [`crate::editor_inset::EDITOR_PADDING_PX`], the track and its strip lie wholly inside
//! padding that has already been subtracted, so the bar never covers a glyph at any pane
//! width, capped or not.
//!
//! **The bar therefore does not enter `grid_size_for_pane`, and that is the
//! load-bearing half.** If it consumed grid width, a pane's column count would drop
//! by one the instant its buffer overflowed the window and rise again when it fit —
//! a text reflow triggered by scrolling, and a `resize_grid` issued on the scroll
//! path.
//!
//! ## Where it diverges from its counterpart
//!
//! [`ScrollbarGeometry`], [`ScrollbarDrag`] and [`scrollbar_alpha`] port the macOS bar's rules
//! (`crates/wolf-macos/Sources/WolfKeyMap/ScrollbarGeometry.swift` and
//! `crates/wolf-macos/Sources/WolfKeyMap/ScrollbarSeam.swift`), and differ in these:
//!
//! - The track spans the grid rectangle's whole height, [`SCROLLBAR_MARGIN_PX`] in from the
//!   pane's right edge.
//! - Only the thumb is drawn, never the track: a full-height trough is a tall thin
//!   high-contrast mark beside the text of every OCR capture whose buffer overflows.
//! - A track press follows GTK's `gtk-primary-button-warps-slider`, the `warps` of
//!   [`ScrollbarGeometry::press`].
//! - The fade is that of GTK's overlay scrollbars: [`scrollbar_alpha`] takes
//!   `gtk-overlay-scrolling` and `gtk-enable-animations`, and its delay, duration and curve
//!   are those of `GtkScrolledWindow`'s indicators.
//! - A drag is paced by the frame clock, so [`ScrollbarDrag`] has no frame interval.
//!
//! No row count is subtracted as a `u64` that could underflow, on malformed rows too, since an
//! underflow is a debug-build panic: the projection widens the rows to `f64` before it
//! subtracts, and a page saturates what it subtracts.

use crate::editor_inset::GridRect;
use crate::statusbar_layout::blend;
use wolf_core::{Rgb, ScrollRows, TerminalScrollbar};

/// Width of the scrollbar's track and thumb, in device pixels.
pub const SCROLLBAR_THICKNESS_PX: f64 = 8.0;

/// Gap between the track's right edge and the pane's, in device pixels.
pub const SCROLLBAR_MARGIN_PX: f64 = 6.0;

/// Floor under the thumb's height, so a huge buffer still shows something
/// grabbable; the track's height caps it.
pub const SCROLLBAR_MIN_THUMB_PX: f64 = 24.0;

/// The thumb's alpha against the editor background while the bar is fully shown.
pub const SCROLLBAR_THUMB_ALPHA: f64 = 0.45;

/// The neutral grey the thumb is blended from, on every channel.
pub const SCROLLBAR_GREY: u8 = 128;

/// How long an overlay bar stays fully shown after its last activity, in microseconds: GTK's
/// `INDICATOR_FADE_OUT_DELAY`.
pub const SCROLLBAR_FADE_DELAY_US: i64 = 2_000_000;

/// How long an overlay bar then takes to fade out, in microseconds: GTK's
/// `INDICATOR_FADE_OUT_DURATION`.
pub const SCROLLBAR_FADE_DURATION_US: i64 = 1_000_000;

/// A pane's scrollbar, pane-local: its track, its thumb and the strip the pointer finds it by,
/// projected from a window's rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGeometry {
    /// The full scroll range, [`SCROLLBAR_THICKNESS_PX`] wide and as tall as the grid rectangle.
    pub track: GridRect,
    /// The visible part of the document, always inside `track`.
    pub thumb: GridRect,
    /// Where the pointer is over the bar, for a press or a hover: the track's height, from the
    /// track's left edge to the pane's right edge.
    pub strip: GridRect,
    /// The rows the bar is projected from.
    pub rows: ScrollRows,
}

/// What a primary press on a scrollbar's track does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollbarPress {
    /// On the thumb: a drag that holds the pointer `grab` pixels below the thumb's top.
    Drag {
        /// How far below the thumb's top the pointer holds it.
        grab: f64,
    },
    /// Off the thumb with `gtk-primary-button-warps-slider` unset: one window height toward the
    /// press, to `row`.
    Page {
        /// The row to scroll to.
        row: u64,
    },
    /// Off the thumb with `gtk-primary-button-warps-slider` set: the thumb's middle to the
    /// press, at `row`, and a drag that holds the pointer there, `grab` pixels below the
    /// thumb's top.
    Jump {
        /// The row to scroll to.
        row: u64,
        /// How far below the thumb's top the pointer holds it.
        grab: f64,
    },
}

/// Widens a row count to `f64`, which every subtraction of rows here is taken in.
#[allow(
    clippy::cast_precision_loss,
    reason = "a row count above 2^53 is unreachable, and the alternative — subtracting in u64 — \
              underflows on malformed rows"
)]
fn as_rows(v: u64) -> f64 {
    v as f64
}

/// The row nearest `v`, saturating: `0` for a negative or NaN `v`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a float-to-integer `as` saturates, and every caller passes a row in [0, total]"
)]
fn to_row(v: f64) -> u64 {
    v.round() as u64
}

/// Widens a span of microseconds to `f64`.
#[allow(
    clippy::cast_precision_loss,
    reason = "a span above 2^53 microseconds is over 285 years"
)]
fn as_micros(v: i64) -> f64 {
    v as f64
}

impl ScrollbarGeometry {
    /// The bar of a pane `pane_w` device pixels wide whose grid paints into `grid`, projected
    /// from `rows`, as `Snapshot::scroll_rows` or [`terminal_rows`] give them.
    ///
    /// `None` when there is nothing to draw: a non-finite `pane_w`, `grid.y` or `grid.h`, a
    /// window of no rows, a document that fits its window, a pane too narrow for the bar, or a
    /// grid of no height. It reads nothing of `grid` but its `y` and `h`.
    ///
    /// The thumb is `height / total` of the track, floored at [`SCROLLBAR_MIN_THUMB_PX`] and
    /// capped at the track, so it keeps its size while the document scrolls. Its top travels
    /// the track less the thumb, `above / (total - height)` of the way, so a floored thumb still
    /// meets the track's end at the document's last screen, and [`Self::row`] inverts that.
    #[must_use]
    pub fn new(pane_w: f64, grid: GridRect, rows: ScrollRows) -> Option<Self> {
        if ![pane_w, grid.y, grid.h].iter().all(|v| v.is_finite()) {
            return None;
        }
        let total = as_rows(rows.total);
        let visible = as_rows(rows.height);
        if visible <= 0.0 || visible >= total {
            return None;
        }
        let x = pane_w - SCROLLBAR_MARGIN_PX - SCROLLBAR_THICKNESS_PX;
        if x < 0.0 || grid.h <= 0.0 {
            return None;
        }
        let track = GridRect {
            x,
            y: grid.y,
            w: SCROLLBAR_THICKNESS_PX,
            h: grid.h,
        };
        let thumb_h = (track.h * visible / total)
            .max(SCROLLBAR_MIN_THUMB_PX)
            .min(track.h);
        let travelled = (as_rows(rows.above) / (total - visible)).min(1.0);
        Some(Self {
            track,
            thumb: GridRect {
                x,
                y: track.y + travelled * (track.h - thumb_h),
                w: SCROLLBAR_THICKNESS_PX,
                h: thumb_h,
            },
            strip: GridRect {
                x,
                y: track.y,
                w: pane_w - x,
                h: track.h,
            },
            rows,
        })
    }

    /// Whether pane-local `(x, y)` is on [`Self::strip`], its right and bottom edges excluded,
    /// as the next pane's.
    #[must_use]
    pub fn is_on_strip(&self, x: f64, y: f64) -> bool {
        let strip = self.strip;
        (strip.x..strip.x + strip.w).contains(&x) && (strip.y..strip.y + strip.h).contains(&y)
    }

    /// The row whose scroll puts the thumb's top at `y`, clamped to the track: `0` at the
    /// track's top and `total - height` with the thumb at its bottom. `None` for a non-finite
    /// `y`, or a thumb that fills its track and cannot move.
    #[must_use]
    pub fn row(&self, y: f64) -> Option<u64> {
        let travel = self.track.h - self.thumb.h;
        if !y.is_finite() || travel <= 0.0 {
            return None;
        }
        let fraction = ((y - self.track.y) / travel).clamp(0.0, 1.0);
        let last = as_rows(self.rows.total) - as_rows(self.rows.height);
        Some(to_row(fraction * last))
    }

    /// What a primary press at height `y` on the strip does, `warps` being GTK's
    /// `gtk-primary-button-warps-slider`; `None` for a `y` off the track.
    ///
    /// A page stops at the document's first row and at its last screen, `total - height`.
    #[must_use]
    pub fn press(&self, y: f64, warps: bool) -> Option<ScrollbarPress> {
        let (track, thumb) = (self.track, self.thumb);
        if !(track.y..track.y + track.h).contains(&y) {
            return None;
        }
        if (thumb.y..thumb.y + thumb.h).contains(&y) {
            return Some(ScrollbarPress::Drag { grab: y - thumb.y });
        }
        if warps {
            let grab = thumb.h / 2.0;
            return self
                .row(y - grab)
                .map(|row| ScrollbarPress::Jump { row, grab });
        }
        let ScrollRows {
            total,
            above,
            height,
        } = self.rows;
        if y < thumb.y {
            return Some(ScrollbarPress::Page {
                row: above.saturating_sub(height),
            });
        }
        let last = total.saturating_sub(height);
        let from = above.min(last);
        Some(ScrollbarPress::Page {
            row: from + height.min(last - from),
        })
    }
}

/// A thumb drag: where the pointer holds the thumb, and the rows it asks for, at most one a
/// frame, the latest winning.
///
/// The glue moves it at each drag event and takes [`Self::frame`] at each tick of the frame
/// clock, and once more at the release, so a row the pointer rests on is still asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarDrag {
    /// How far below the thumb's top the pointer holds it, in pixels.
    grab: f64,
    /// The row last asked for, `None` before any.
    sent: Option<u64>,
    /// The row the pointer moved to since then, waiting for the next frame.
    pending: Option<u64>,
}

impl ScrollbarDrag {
    /// A drag holding the thumb `grab` pixels below its top, after asking for `sent`, as a jump
    /// does, or for nothing.
    #[must_use]
    pub fn new(grab: f64, sent: Option<u64>) -> Self {
        Self {
            grab,
            sent,
            pending: None,
        }
    }

    /// How far below the thumb's top the pointer holds it, in pixels.
    #[must_use]
    pub fn grab(&self) -> f64 {
        self.grab
    }

    /// The row last asked for, `None` before any.
    #[must_use]
    pub fn sent(&self) -> Option<u64> {
        self.sent
    }

    /// The pointer moved to where the thumb's top asks for `row`. It waits for the next frame
    /// in place of any row an earlier move left waiting, and nothing waits when it is `sent`.
    pub fn move_to(&mut self, row: u64) {
        self.pending = (self.sent != Some(row)).then_some(row);
    }

    /// A frame: the row to ask for now, which becomes `sent`; `None` when none waits.
    pub fn frame(&mut self) -> Option<u64> {
        let row = self.pending.take()?;
        self.sent = Some(row);
        Some(row)
    }
}

/// The bars' opacity, from `0` to `1`: `overlay` for GTK's `gtk-overlay-scrolling`, `held` while
/// the pointer is on a bar's strip or holds a thumb, `elapsed_us` the microseconds since the
/// bars' last activity, and `animate` for GTK's `gtk-enable-animations`.
///
/// A bar that is no overlay always shows. An overlay one shows while held and for
/// [`SCROLLBAR_FADE_DELAY_US`] after its last activity, then fades out over
/// [`SCROLLBAR_FADE_DURATION_US`] on GTK's ease-out cubic, or at once with `animate` unset.
#[must_use]
pub fn scrollbar_alpha(overlay: bool, held: bool, elapsed_us: i64, animate: bool) -> f64 {
    if !overlay || held || elapsed_us < SCROLLBAR_FADE_DELAY_US {
        return 1.0;
    }
    if !animate {
        return 0.0;
    }
    let faded = as_micros(elapsed_us - SCROLLBAR_FADE_DELAY_US);
    let t = (faded / as_micros(SCROLLBAR_FADE_DURATION_US)).min(1.0);
    (1.0 - t).powi(3)
}

/// The thumb's colour over the editor's own default background `bg`, with the bar at opacity
/// `alpha`.
///
/// [`SCROLLBAR_GREY`] on every channel over `bg` at `alpha` times [`SCROLLBAR_THUMB_ALPHA`],
/// through [`crate::statusbar_layout`]'s own blend rather than a second copy of it: one
/// rounding rule, so the strip's colours and this one cannot drift. Blending rather than
/// compositing with an alpha also keeps this crate's "no `set_source_rgba` on the draw path"
/// property — the thumb is painted over an already-filled background, so the two produce the
/// same pixels.
#[must_use]
pub fn scrollbar_thumb_color(bg: Rgb, alpha: f64) -> Rgb {
    blend(
        Rgb {
            r: SCROLLBAR_GREY,
            g: SCROLLBAR_GREY,
            b: SCROLLBAR_GREY,
        },
        bg,
        SCROLLBAR_THUMB_ALPHA * alpha,
    )
}

/// A terminal frame's scrollbar as the rows [`ScrollbarGeometry::new`] projects: `offset` rows
/// above a window of `len` rows, of `total`.
#[must_use]
pub fn terminal_rows(bar: TerminalScrollbar) -> ScrollRows {
    ScrollRows {
        total: bar.total,
        above: bar.offset,
        height: bar.len,
    }
}

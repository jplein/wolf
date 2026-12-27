//! What the page of an edit pane that edits in place tells core of where it is scrolled, and the
//! slice of a tall active range core asks Neovim for in answer, as
//! specs/edit-in-place.md#the-slice specifies.
//!
//! The page's `view()` answers a [`PageView`] as JSON, which a front-end forwards unread as an
//! [`InputEvent::PageView`](crate::InputEvent::PageView); the input pump resolves it with
//! [`request`] when it reaches it.

use crate::render::{InPlaceFrame, Snapshot};

/// The frame a [`PageView`] was computed against: the presentation's body version and table
/// lines, which name the active range and not where its view stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ViewedFrame {
    /// The [`InPlaceFrame::body_version`] of the presented frame.
    pub version: u64,
    /// The presented frame's [`InPlaceFrame::table_first`].
    pub first: u32,
    /// The presented frame's [`InPlaceFrame::table_last`].
    pub last: u32,
}

impl ViewedFrame {
    /// Whether this names `frame`'s active range.
    pub(crate) fn names(&self, frame: &InPlaceFrame) -> bool {
        (frame.body_version, frame.table_first, frame.table_last)
            == (self.version, self.first, self.last)
    }
}

/// What the page draws at one cell row of a [`PageView`]'s `shows`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shown {
    /// A unit outside the slot, by its first line in the body's unit table.
    Line(u32),
    /// The slot, by the range row it draws there.
    Row(u32),
}

/// Where the page is scrolled against the slot of the frame it presents, as `view()` answers it.
///
/// A reader ignores a member it does not know, so members can be added.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PageView {
    /// The frame the view was computed against.
    pub frame: ViewedFrame,
    /// The viewport's top less the slot's top, in cells of the page.
    pub top: f64,
    /// The viewport's height, in cells of the page.
    pub height: f64,
    /// What the page shows at each cell row from one viewport above the viewport to one below
    /// it, `None` past either end of the document, which Neovim's remapped scroll commands read
    /// (specs/edit-in-place.md#vims-scroll-commands).
    #[serde(default)]
    pub shows: Vec<Option<Shown>>,
    /// How many cells taller the slot stands than the range's rendered form, negative when it is
    /// shorter.
    #[serde(default)]
    pub grown: f64,
}

/// The slice of window `win`'s active range core asks `_G.wolf_show_slice` for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SliceRequest {
    /// The window.
    pub(crate) win: i64,
    /// The frame's [`InPlaceFrame::tick`].
    pub(crate) tick: u64,
    /// The frame's [`InPlaceFrame::table_first`].
    pub(crate) table_first: u32,
    /// The frame's [`InPlaceFrame::table_last`].
    pub(crate) table_last: u32,
    /// The range row the window's first row is to show.
    pub(crate) anchor: u32,
    /// The first range row the viewport covers whole.
    pub(crate) low: u32,
    /// The last range row the viewport covers whole, never above `low`.
    pub(crate) high: u32,
}

/// The [`InPlaceFrame::tick`] of window `win`'s frame in `snapshot` when `view`, a [`PageView`]
/// as JSON, parses and names that frame, which core then gives Neovim with the view.
pub(crate) fn frame_tick(snapshot: &Snapshot, win: i64, view: &str) -> Option<u64> {
    let view: PageView = serde_json::from_str(view).ok()?;
    let frame = snapshot.in_place_frames.get(&win)?;
    view.frame.names(frame).then_some(frame.tick)
}

/// The slice window `win` of `snapshot` is to show for `view`, a [`PageView`] as JSON, or `None`
/// when core asks Neovim nothing: a view that does not parse or measures nothing, a window with
/// no frame, grid or rows, a view of another range than the window's frame, and a view whose
/// covered rows the page already paints.
pub(crate) fn request(snapshot: &Snapshot, win: i64, view: &str) -> Option<SliceRequest> {
    let view: PageView = serde_json::from_str(view).ok()?;
    let frame = snapshot.in_place_frames.get(&win)?;
    if !view.frame.names(frame) {
        return None;
    }
    let grid = snapshot.grid(snapshot.grid_for_win(win)?)?;
    let rows = i64::from(frame.rows);
    let grid_rows = i64::try_from(grid.rows).ok()?;
    if !(view.top.is_finite() && view.height.is_finite() && view.height > 0.0) || rows == 0 {
        return None;
    }
    let bottom = view.top + view.height;
    let covered = (view.top.floor() as i64).clamp(0, rows - 1)
        ..=(bottom.ceil() as i64 - 1).clamp(0, rows - 1);
    let now = i64::from(frame.anchor);
    let shown_last = (now + grid_rows).min(rows) - 1;
    // Less the rows Neovim marks. See specs/edit-in-place.md#the-slice
    let marked_below = frame.cut && now + grid_rows < rows;
    let painted = now + i64::from(frame.skipcol > 0)..=shown_last - i64::from(marked_below);
    if painted.contains(covered.start()) && painted.contains(covered.end()) {
        return None;
    }
    let spare = grid_rows - (covered.end() - covered.start() + 1);
    let anchor = (covered.start() - spare.div_euclid(2)).clamp(0, (rows - grid_rows).max(0));
    let whole_first = view.top.ceil() as i64;
    let whole_last = bottom.floor() as i64 - 1;
    let low = whole_first.clamp(0, rows - 1);
    let high = whole_last.clamp(0, rows - 1).max(low);
    Some(SliceRequest {
        win,
        tick: frame.tick,
        table_first: frame.table_first,
        table_last: frame.table_last,
        anchor: u32::try_from(anchor).ok()?,
        low: u32::try_from(low).ok()?,
        high: u32::try_from(high).ok()?,
    })
}

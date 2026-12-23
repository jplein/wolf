//! What the page of an edit pane that edits in place says is under a point, and the target core
//! resolves a click there to, as specs/edit-in-place.md#clicks specifies.
//!
//! The page's `hit(x, y)` answers a [`PageHit`] as JSON, which a front-end forwards unread in an
//! [`InputEvent::PageMouse`](crate::InputEvent::PageMouse); the input pump resolves it when it
//! reaches it.

use crate::markdown::projection::Side;
use crate::markdown::slice::ViewedFrame;
use crate::render::Snapshot;

/// What the page draws at a point, as `hit(x, y)` answers it: a cell of the presented grid or a
/// position in a unit's rendered text.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PageHit {
    /// The presentation the page drew, as `view()` names it.
    pub frame: ViewedFrame,
    /// The cell of the presented grid at the point, when the point is in the slot.
    #[serde(default)]
    pub cell: Option<HitCell>,
    /// The position in rendered text nearest the point, when it is outside the slot.
    #[serde(default)]
    pub text: Option<HitText>,
}

/// A cell of the window's grid, as the page presents it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HitCell {
    /// The grid row.
    pub row: u32,
    /// The grid column.
    pub col: u32,
}

/// A caret position in a unit's rendered text.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HitText {
    /// The unit's first line in the body's unit table.
    pub first: u32,
    /// The unit's last line in the body's unit table.
    pub last: u32,
    /// The position's offset in the unit's rendered text
    /// (specs/edit-in-place-page.md#a-units-rendered-text).
    pub offset: u32,
    /// The top of the unit's box in the viewport's CSS pixels.
    pub top: f64,
    /// Whether the position lies inside a link.
    pub link: bool,
}

/// What a [`PageHit`] resolves to against the window's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    /// A cell of the window's grid.
    Cell {
        /// The window's grid.
        grid: u64,
        /// The grid row.
        row: u32,
        /// The grid column.
        col: u32,
    },
    /// A position in the source that a click on rendered text moves the cursor to.
    Text {
        /// The click `_G.wolf_page_click` takes.
        click: Click,
        /// Whether the position lies inside a link.
        link: bool,
    },
}

/// The arguments of `_G.wolf_page_click` for a click on rendered text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Click {
    /// The [`PreviewBody::tick`](crate::PreviewBody::tick) of the body the page showed.
    pub(crate) tick: u64,
    /// The clicked unit's first line in that body's unit table.
    pub(crate) unit_first: u32,
    /// The 1-based source line the position maps to in that body.
    pub(crate) line: u32,
    /// The byte column the position maps to.
    pub(crate) col: u32,
    /// The top of the clicked unit's box in the viewport's CSS pixels.
    pub(crate) top: f64,
}

/// What `hit`, a [`PageHit`] as JSON, resolves to in window `win` of `snapshot`, or `None` when
/// it does not parse, holds neither or both of a cell and a text position, or names a frame or
/// body the window does not show.
pub(crate) fn resolve(snapshot: &Snapshot, win: i64, hit: &str) -> Option<Target> {
    let hit: PageHit = serde_json::from_str(hit).ok()?;
    let (frame, body) = snapshot.in_place_frame(win)?;
    match (hit.cell, hit.text) {
        (Some(cell), None) => {
            if !hit.frame.names(frame) {
                return None;
            }
            Some(Target::Cell {
                grid: snapshot.grid_for_win(win)?,
                row: cell.row,
                col: cell.col,
            })
        }
        (None, Some(text)) => {
            if hit.frame.version != frame.body_version || !text.top.is_finite() {
                return None;
            }
            let at = body.projection.to_source(
                &body.units,
                text.first,
                text.last,
                text.offset,
                Side::Start,
            )?;
            Some(Target::Text {
                click: Click {
                    tick: body.tick,
                    unit_first: text.first,
                    line: at.line,
                    col: at.col,
                    top: text.top,
                },
                link: text.link,
            })
        }
        _ => None,
    }
}

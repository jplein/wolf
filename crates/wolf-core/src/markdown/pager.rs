//! What core hands a preview's page for its window's pager keys and cursor, and the view of that
//! page read back as positions of the scratch, as
//! specs/preview-navigation.md#the-cursor-and-the-page and specs/preview-navigation.md#the-view
//! specify.
//!
//! [`build`] answers the string a front-end hands the page logic's `window.__wolfPager.present`,
//! from the window's [`Pager`](crate::render::Pager) and the text map of its source's newest
//! body, with the search line that holds the window (specs/preview-navigation.md#a-search-line).
//! The page's `window.__wolfPager.view()` answers a view as JSON, which a front-end forwards
//! unread as an [`InputEvent::PageView`](crate::InputEvent::PageView); the input pump resolves it
//! with [`resolve_view`] when it reaches it.

use crate::markdown::preview_text::TextRange;
use crate::markdown::projection::preview_matches;
use crate::render::{PagerLand, PagerScroll, PagerSearch, PreviewBody, Snapshot};

/// The presentation [`build`] serializes.
#[derive(serde::Serialize)]
struct Presentation {
    /// The window's [`Pager::follow`](crate::render::Pager::follow).
    follow: u64,
    /// The cursor's place, as a unit's first and last line and offsets into its rendered text,
    /// or `None` for a cursor whose character maps to nothing on the page.
    place: Option<[u32; 4]>,
    /// `"top"` for a cursor on the scratch's first line, `"end"` for one on its last and not its
    /// first, `None` otherwise.
    edge: Option<&'static str>,
    /// The window's running counts.
    scroll: PagerScroll,
    /// The search line that holds the window, `None` while none does.
    search: Option<PagerSearch>,
    /// The window's running count of the search lines that held it and ended.
    land: PagerLand,
}

/// The view a page answers, as `{first, last}`, each a unit's first and last line and an offset
/// into its rendered text.
#[derive(serde::Deserialize)]
struct PageView {
    first: [u32; 3],
    last: [u32; 3],
}

/// A preview page's view resolved to positions of its scratch: 1-based lines and 0-based byte
/// columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PagerView {
    /// The line of the first character in view.
    pub first_line: u32,
    /// That character's column.
    pub first_col: u32,
    /// The line of the last character in view.
    pub last_line: u32,
    /// That character's column.
    pub last_col: u32,
}

/// The newest body of the source preview window `win` shows, or `None` when `snapshot` holds no
/// preview in the window or no body of its source.
fn body_of(snapshot: &Snapshot, win: i64) -> Option<&PreviewBody> {
    let preview = snapshot.previews.get(&win)?;
    snapshot.preview_bodies.get(&preview.source_bufnr)
}

/// The presentation of preview window `win`'s pager, as the JSON string the page logic's
/// `window.__wolfPager.present(p)` takes, or `None` when the window has no
/// [`Snapshot::pagers`] entry, shows no preview or its source has no body.
///
/// While a search line holds the window, the cursor's place is its current match's page range
/// when [`preview_matches`] finds one, since the cursor stands past that match's end, which can
/// be past its line's (specs/preview-navigation.md#a-search-line).
#[must_use]
pub fn build(snapshot: &Snapshot, win: i64) -> Option<String> {
    let pager = snapshot.pagers.get(&win)?;
    let body = body_of(snapshot, win)?;
    let current = pager
        .search
        .and_then(|_| preview_matches(snapshot, win))
        .and_then(|found| found.current);
    let place = current
        .or_else(|| {
            body.text_map
                .to_page(
                    &body.units,
                    &[TextRange {
                        line: pager.line,
                        start: pager.col,
                        end: pager.col.saturating_add(1),
                    }],
                )
                .first()
                .copied()
        })
        .map(|p| [p.first, p.last, p.start, p.end]);
    let edge = if pager.line == 1 {
        Some("top")
    } else if pager.line == pager.lines {
        Some("end")
    } else {
        None
    };
    let presentation = Presentation {
        follow: pager.follow,
        place,
        edge,
        scroll: pager.scroll,
        search: pager.search,
        land: pager.land,
    };
    serde_json::to_string(&presentation).ok()
}

/// Resolves `view`, the view preview window `win`'s page answered, to positions of its scratch
/// through the text map of its source's newest body, or `None` when `snapshot` holds no preview
/// in the window or no body of its source, `view` does not parse, or it names a unit the body's
/// table lacks.
#[must_use]
pub fn resolve_view(snapshot: &Snapshot, win: i64, view: &str) -> Option<PagerView> {
    let body = body_of(snapshot, win)?;
    let view: PageView = serde_json::from_str(view).ok()?;
    let at = |[f, l, offset]: [u32; 3]| body.text_map.from_page(&body.units, f, l, offset);
    let (first_line, first_col) = at(view.first)?;
    let (last_line, last_col) = at(view.last)?;
    Some(PagerView {
        first_line,
        first_col,
        last_line,
        last_col,
    })
}

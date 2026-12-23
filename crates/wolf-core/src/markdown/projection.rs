//! The projection of a body: which stretches of each unit's rendered text come from which bytes of
//! the source, so that a range of the source maps to the text of the page that shows it, and back
//! (specs/edit-in-place-page.md#the-projection).
//!
//! [`super::render_body_with_projection`] builds a [`Projection`] from the events of the render
//! that builds the body and its unit table, so the three never disagree. [`Projection::to_page`]
//! maps source ranges to [`PageRange`]s, [`Projection::to_source`] maps an offset of a unit's
//! rendered text back to a [`SourcePosition`], and [`paint_string`] writes the string the page
//! logic's `paint()` takes, which [`search_paint`] answers for a window's search matches. Every
//! offset into rendered text counts UTF-8 bytes.

use std::fmt::Write as _;
use std::ops::Range;

use super::Unit;
use crate::render::Snapshot;

/// The name of the set of search matches in a [`paint_string`], and of the highlight the page
/// paints them under.
pub const SEARCH_SET: &str = "wolf-search";

/// The name of the set of the current search match in a [`paint_string`], and of the highlight
/// the page paints it under.
pub const CURRENT_SET: &str = "wolf-cur-search";

/// A range of the source: a 1-based line and a start and an end byte offset from that line's
/// first byte, the end past the line's end for a range that runs on into later lines. On the
/// wire it is a `[line, start, end]` triple.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "SourceRangeWire", into = "SourceRangeWire")]
pub struct SourceRange {
    /// The 1-based line the offsets count from.
    pub line: u32,
    /// The offset of the range's first byte from the line's first byte.
    pub start: u32,
    /// The offset of the byte past the range's last from the line's first byte.
    pub end: u32,
}

/// A [`SourceRange`] on the wire, as `[line, start, end]`.
type SourceRangeWire = (u32, u32, u32);

impl From<SourceRangeWire> for SourceRange {
    fn from((line, start, end): SourceRangeWire) -> Self {
        SourceRange { line, start, end }
    }
}

impl From<SourceRange> for SourceRangeWire {
    fn from(r: SourceRange) -> Self {
        (r.line, r.start, r.end)
    }
}

/// A range of a unit's rendered text: the unit, by the first and last line its tags name, and the
/// offsets of its first byte and past its last into that unit's rendered text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRange {
    /// The unit's first line, 1-based.
    pub first: u32,
    /// The unit's last line, 1-based and inclusive.
    pub last: u32,
    /// The offset of the range's first byte into the unit's rendered text.
    pub start: u32,
    /// The offset past the range's last byte into the unit's rendered text.
    pub end: u32,
}

/// Which end of a range an offset given to [`Projection::to_source`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// A range's start: the offset maps to the byte of the character after it.
    Start,
    /// A range's end: the offset maps to the byte past the character before it.
    End,
}

/// A position in the source: a 1-based line and a 0-based byte column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourcePosition {
    /// The 1-based line.
    pub line: u32,
    /// The byte offset from the line's first byte.
    pub col: u32,
}

/// The map from a body's source to the rendered text of its units, as
/// specs/edit-in-place-page.md#mapping says.
///
/// The default projection holds no line, so it maps every range to nothing: what a body read
/// from a field map with no projection carries.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Projection {
    /// The byte offset of each line's first byte, for the lines Neovim counts.
    lines: Vec<u32>,
    /// The stretches of rendered text, in document order, so in source order and unit order.
    stretches: Vec<Stretch>,
}

/// One stretch of a unit's rendered text and the source bytes it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "StretchWire", into = "StretchWire")]
struct Stretch {
    /// The unit's index in the body's unit table.
    unit: u32,
    /// The stretch's offset into the unit's rendered text.
    at: u32,
    /// The stretch's length in the unit's rendered text.
    len: u32,
    /// The first source byte the stretch comes from.
    start: u32,
    /// The byte past the last source byte the stretch comes from; `start` for a stretch that
    /// renders from no byte.
    end: u32,
    /// Whether the stretch maps byte for byte, rather than as a whole.
    exact: bool,
}

/// A [`Stretch`] on the wire, as `[unit, at, len, start, end, exact]`, which keeps a long body's
/// projection a fraction of a map per stretch.
type StretchWire = (u32, u32, u32, u32, u32, bool);

impl From<StretchWire> for Stretch {
    fn from((unit, at, len, start, end, exact): StretchWire) -> Self {
        Stretch {
            unit,
            at,
            len,
            start,
            end,
            exact,
        }
    }
}

impl From<Stretch> for StretchWire {
    fn from(s: Stretch) -> Self {
        (s.unit, s.at, s.len, s.start, s.end, s.exact)
    }
}

/// `value` as a `u32`, saturated.
fn narrow(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl Projection {
    /// Maps each of `ranges` against the body whose unit table is `units`, in order, to a page
    /// range for each unit whose rendered text it covers, in unit order: from the least offset it
    /// covers to the greatest. A range covers a stretch's bytes it overlaps, all of a stretch that
    /// maps as a whole, and a stretch that renders from no byte only when it runs across that
    /// stretch's point. A range on a line past the source, or one that covers no rendered text,
    /// maps to nothing.
    #[must_use]
    pub fn to_page(&self, units: &[Unit], ranges: &[SourceRange]) -> Vec<PageRange> {
        let mut pages = Vec::new();
        for range in ranges {
            let Some(&base) = range
                .line
                .checked_sub(1)
                .and_then(|index| self.lines.get(index as usize))
            else {
                continue;
            };
            let a = u64::from(base) + u64::from(range.start);
            let b = u64::from(base) + u64::from(range.end);
            // Stretches are disjoint and in source order, so those it covers are consecutive.
            let first = self.stretches.partition_point(|s| u64::from(s.end) <= a);
            let mut covered: Vec<(u32, u32, u32)> = Vec::new();
            for s in self.stretches[first..]
                .iter()
                .take_while(|s| u64::from(s.start) < b)
            {
                if !(a < u64::from(s.end) && b > u64::from(s.start)) {
                    continue;
                }
                let (lo, hi) = if s.exact {
                    let from = a.max(u64::from(s.start)) - u64::from(s.start);
                    let to = b.min(u64::from(s.end)) - u64::from(s.start);
                    (s.at + narrow(from as usize), s.at + narrow(to as usize))
                } else {
                    (s.at, s.at + s.len)
                };
                if lo >= hi {
                    continue;
                }
                match covered.last_mut() {
                    Some((unit, from, to)) if *unit == s.unit => {
                        *from = (*from).min(lo);
                        *to = (*to).max(hi);
                    }
                    _ => covered.push((s.unit, lo, hi)),
                }
            }
            for (unit, start, end) in covered {
                if let Some(u) = units.get(unit as usize) {
                    pages.push(PageRange {
                        first: u.first_line,
                        last: u.last_line,
                        start,
                        end,
                    });
                }
            }
        }
        pages
    }

    /// Maps `offset` into the rendered text of the unit of `units` whose lines are `first` to
    /// `last` back to a source position, as `side` of a range, or `None` when no unit has those
    /// lines.
    ///
    /// A range's start maps to the byte of the character after the offset and its end to the byte
    /// past the character before it; text that maps as a whole maps to its first byte and past its
    /// last. An offset with no character after it maps to the end of the unit's text, one with
    /// none before it to its start, and every offset of a unit with no rendered text to its first
    /// line's first byte.
    #[must_use]
    pub fn to_source(
        &self,
        units: &[Unit],
        first: u32,
        last: u32,
        offset: u32,
        side: Side,
    ) -> Option<SourcePosition> {
        let index = units
            .iter()
            .position(|u| u.first_line == first && u.last_line == last)?;
        let unit = narrow(index);
        let from = self.stretches.partition_point(|s| s.unit < unit);
        let to = from + self.stretches[from..].partition_point(|s| s.unit == unit);
        let own = &self.stretches[from..to];
        let (Some(head), Some(tail)) = (own.first(), own.last()) else {
            return Some(SourcePosition {
                line: first,
                col: 0,
            });
        };
        let byte = match side {
            Side::Start => match own.iter().find(|s| offset < s.at + s.len) {
                Some(s) if offset >= s.at && s.exact => s.start + (offset - s.at),
                Some(s) => s.start,
                None => tail.end,
            },
            Side::End => match own.iter().rev().find(|s| offset > s.at) {
                Some(s) if offset <= s.at + s.len && s.exact => s.start + (offset - s.at),
                Some(s) => s.end,
                None => head.start,
            },
        };
        Some(self.position(byte))
    }

    /// Byte `byte` of the source as the last line that starts at or before it and its offset from
    /// that line's first byte.
    fn position(&self, byte: u32) -> SourcePosition {
        let index = self
            .lines
            .partition_point(|&start| start <= byte)
            .saturating_sub(1);
        let start = self.lines.get(index).copied().unwrap_or(0);
        SourcePosition {
            line: narrow(index + 1),
            col: byte - start.min(byte),
        }
    }
}

/// What a page is told to scroll to by a [`paint_string_scrolled`] string
/// (specs/edit-in-place-page.md#painting).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScrollTo {
    /// To the current match: to slot row `row` while the match lies in the active range, else to
    /// the first range of [`CURRENT_SET`] the page paints.
    Match {
        /// The slot row that holds the match's first byte, `None` outside the active range.
        row: Option<u32>,
    },
    /// Back to where the page stood before the first [`ScrollTo::Match`] it ran.
    Back,
}

/// The scroll command a [`paint_string_scrolled`] string carries, which the page runs once per
/// `seq` (specs/edit-in-place-page.md#painting).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PaintScroll {
    /// Differs from the command before, so a string handed to the page twice scrolls once.
    pub seq: u64,
    /// Where the page scrolls.
    pub to: ScrollTo,
}

/// The string the page logic's `paint(s)` takes (specs/edit-in-place-page.md#painting): body
/// `version`'s page ranges in named sets, in order, as
/// `{"version":v,"sets":[{"name":n,"ranges":[[first,last,start,end],…]},…]}` with no spaces.
#[must_use]
pub fn paint_string(version: u64, sets: &[(&str, &[PageRange])]) -> String {
    write_paint(version, sets, None)
}

/// [`paint_string`]'s string with `scroll` after the sets, as
/// `"scroll":{"seq":s,"to":"match"|"back","row":r}`, `row` `null` for none and for
/// [`ScrollTo::Back`] (specs/edit-in-place-page.md#painting).
#[must_use]
pub fn paint_string_scrolled(
    version: u64,
    sets: &[(&str, &[PageRange])],
    scroll: PaintScroll,
) -> String {
    write_paint(version, sets, Some(scroll))
}

/// The JSON of [`paint_string`] and [`paint_string_scrolled`].
fn write_paint(version: u64, sets: &[(&str, &[PageRange])], scroll: Option<PaintScroll>) -> String {
    let mut out = format!("{{\"version\":{version},\"sets\":[");
    for (index, (name, ranges)) in sets.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let name = serde_json::Value::from(*name);
        let _ = write!(out, "{{\"name\":{name},\"ranges\":[");
        for (k, r) in ranges.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{},{},{}]", r.first, r.last, r.start, r.end);
        }
        out.push_str("]}");
    }
    out.push(']');
    if let Some(PaintScroll { seq, to }) = scroll {
        let (to, row) = match to {
            ScrollTo::Match { row } => ("match", row),
            ScrollTo::Back => ("back", None),
        };
        let row = row.map_or_else(|| "null".to_string(), |r| r.to_string());
        let _ = write!(
            out,
            ",\"scroll\":{{\"seq\":{seq},\"to\":\"{to}\",\"row\":{row}}}"
        );
    }
    out.push('}');
    out
}

/// The string the page logic's `paint()` takes for window `win`'s page
/// (specs/edit-in-place.md#search-matches): its buffer's search matches mapped through the
/// projection of the body its frame names, in [`SEARCH_SET`]. `None` while the window has no
/// frame, and while its buffer's matches hold a match, or a current one, and are at another tick
/// than that body.
///
/// While the matches carry a [`TentativeMatch`](crate::render::TentativeMatch) for `win`, the
/// string also holds its current match in [`CURRENT_SET`] and its scroll command, written by
/// [`paint_string_scrolled`] (specs/edit-in-place.md#what-the-page-is-told).
#[must_use]
pub fn search_paint(snap: &Snapshot, win: i64) -> Option<String> {
    let (frame, body) = snap.in_place_frame(win)?;
    let found = snap.search_matches.get(&frame.source_bufnr);
    let tentative = found
        .and_then(|m| m.tentative.as_ref())
        .filter(|t| t.win == win);
    let current = tentative.and_then(|t| t.current);
    let ranges: &[SourceRange] = found.map_or(&[], |m| &m.ranges);
    if let Some(found) = found {
        if (!ranges.is_empty() || current.is_some()) && found.tick != body.tick {
            return None;
        }
    }
    let pages = body.projection.to_page(&body.units, ranges);
    let Some(tentative) = tentative else {
        return Some(paint_string(body.version, &[(SEARCH_SET, &pages)]));
    };
    let current_pages = body.projection.to_page(&body.units, current.as_slice());
    Some(paint_string_scrolled(
        body.version,
        &[(SEARCH_SET, &pages), (CURRENT_SET, &current_pages)],
        tentative.scroll,
    ))
}

/// The projection [`super::render_body_with_projection`]'s render fills, one stretch at a time in
/// document order.
pub(super) struct Builder {
    lines: Vec<u32>,
    stretches: Vec<Stretch>,
    /// The length of each unit's rendered text so far.
    lens: Vec<u32>,
}

impl Builder {
    /// A builder for `source`, whose unit table holds `units` units.
    pub(super) fn new(source: &str, units: usize) -> Self {
        let mut lines = vec![0];
        let bytes = source.as_bytes();
        for (at, &byte) in bytes.iter().enumerate() {
            if byte == b'\n' && at + 1 < bytes.len() {
                lines.push(narrow(at + 1));
            }
        }
        Builder {
            lines,
            stretches: Vec::new(),
            lens: vec![0; units],
        }
    }

    /// Records rendered text of unit `unit` that is the source's bytes `source`, byte for byte.
    pub(super) fn exact(&mut self, unit: usize, source: Range<usize>) {
        let len = source.len();
        self.push(unit, source, len, true);
    }

    /// Records `len` bytes of rendered text of unit `unit` that the source's bytes `source` render
    /// as a whole, or from no byte when `source` is empty.
    pub(super) fn whole(&mut self, unit: usize, source: Range<usize>, len: usize) {
        self.push(unit, source, len, false);
    }

    fn push(&mut self, unit: usize, source: Range<usize>, len: usize, exact: bool) {
        let Some(at) = self.lens.get_mut(unit) else {
            return;
        };
        if len == 0 {
            return;
        }
        let stretch = Stretch {
            unit: narrow(unit),
            at: *at,
            len: narrow(len),
            start: narrow(source.start),
            end: narrow(source.end),
            exact,
        };
        *at = at.saturating_add(stretch.len);
        if let Some(last) = self.stretches.last_mut() {
            let follows = last.exact
                && exact
                && last.unit == stretch.unit
                && last.end == stretch.start
                && last.at + last.len == stretch.at;
            if follows {
                last.len += stretch.len;
                last.end = stretch.end;
                return;
            }
        }
        self.stretches.push(stretch);
    }

    /// The projection the recorded stretches make.
    pub(super) fn finish(self) -> Projection {
        Projection {
            lines: self.lines,
            stretches: self.stretches,
        }
    }
}
